//! Row and column grouping vectors in structured E57 scans.
use crate::{e57_points::Reader, LoadError};
use e57::{E57Writer, PointCloud, Record, RecordDataType, RecordName, RecordValue};
use roxmltree::Node;
use std::{collections::HashMap, fs::File};

const FIELDS: [&str; 3] = ["idElementValue", "startPointIndex", "pointCount"];
const AXES: [&str; 3] = ["cartesianX", "cartesianY", "cartesianZ"];

fn invalid(message: &str) -> LoadError {
    LoadError::InvalidData(format!("invalid E57 line group: {message}"))
}

fn child<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    node.children().find(|n| {
        n.is_element()
            && n.tag_name().name() == name
            && n.tag_name().namespace() == node.tag_name().namespace()
    })
}

#[derive(Clone)]
struct IntegerField {
    slot: usize,
    min: i64,
    max: i64,
}

impl IntegerField {
    fn record(&self) -> Record {
        Record {
            name: coordinate(self.slot),
            data_type: RecordDataType::Integer {
                min: self.min,
                max: self.max,
            },
        }
    }
}

pub(crate) struct Descriptor {
    axis: String,
    offset: u64,
    records: u64,
    // Source bytestreams follow XML prototype order, which varies by writer.
    fields: Vec<IntegerField>,
}

pub(crate) fn descriptors(xml: &str) -> Result<Vec<Option<Descriptor>>, LoadError> {
    if !xml.contains("groupingByLine") {
        return Ok(Vec::new());
    }
    let doc = roxmltree::Document::parse(xml).map_err(|e| invalid(&e.to_string()))?;
    let Some(data) = child(doc.root_element(), "data3D") else {
        return Ok(Vec::new());
    };
    data.children()
        .filter(Node::is_element)
        .map(|scan| {
            let Some(line) =
                child(scan, "pointGroupingSchemes").and_then(|n| child(n, "groupingByLine"))
            else {
                return Ok(None);
            };
            let Some(axis @ ("rowIndex" | "columnIndex")) =
                child(line, "idElementName").and_then(|n| n.text())
            else {
                return Ok(None);
            };
            let groups = child(line, "groups").ok_or_else(|| invalid("missing groups"))?;
            let prototype =
                child(groups, "prototype").ok_or_else(|| invalid("missing prototype"))?;
            let mut fields = Vec::new();
            for node in prototype.children().filter(Node::is_element) {
                let Some(index) = FIELDS
                    .iter()
                    .position(|name| node.tag_name().name() == *name)
                else {
                    return Ok(None);
                };
                if node.attribute("type") != Some("Integer")
                    || node.tag_name().namespace() != prototype.tag_name().namespace()
                {
                    return Ok(None);
                }
                let limit = |name, default| {
                    node.attribute(name)
                        .map(str::parse::<i64>)
                        .transpose()
                        .map(|n| n.unwrap_or(default))
                        .map_err(|_| invalid("integer limit"))
                };
                let min = limit("minimum", i64::MIN)?;
                let max = limit("maximum", i64::MAX)?;
                if max < min {
                    return Err(invalid("reversed integer limits"));
                }
                fields.push(IntegerField {
                    slot: index,
                    min,
                    max,
                });
            }
            if !(0..3).all(|i| fields.iter().filter(|field| field.slot == i).count() == 1) {
                return Ok(None);
            }
            let number = |name| {
                groups
                    .attribute(name)
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| invalid("compressed-vector location or count"))
            };
            Ok(Some(Descriptor {
                axis: axis.into(),
                offset: number("fileOffset")?,
                records: number("recordCount")?,
                fields,
            }))
        })
        .collect()
}

pub(crate) struct LineGroups {
    fields: Vec<IntegerField>,
    axis: String,
    groups: Vec<[i64; 3]>,
    // Each source boundary maps to the number of retained points preceding it.
    boundaries: Vec<(u64, u64)>,
    next: usize,
}

fn coordinate(index: usize) -> RecordName {
    [
        RecordName::CartesianX,
        RecordName::CartesianY,
        RecordName::CartesianZ,
    ][index]
        .clone()
}

impl Descriptor {
    pub(crate) fn read(
        &self,
        reader: &mut Reader,
        scan: &PointCloud,
    ) -> Result<LineGroups, LoadError> {
        // The raw reader accepts a compressed-vector descriptor and decodes
        // the integer streams without applying coordinate conversions.
        let mut vector = PointCloud::default();
        vector.file_offset = self.offset;
        vector.records = self.records;
        vector.prototype = self.fields.iter().map(IntegerField::record).collect();
        let mut groups = Vec::new();
        let mut boundaries = Vec::new();
        for raw in reader.pointcloud_raw(&vector)? {
            let mut row = [0; 3];
            for (value, field) in raw?.into_iter().zip(&self.fields) {
                let RecordValue::Integer(value) = value else {
                    return Err(invalid("expected integer group fields"));
                };
                row[field.slot] = value;
            }
            let [id, start, count] = row;
            let end = start
                .checked_add(count)
                .ok_or_else(|| invalid("group interval overflow"))?;
            if id < 0 || start < 0 || count < 0 || end as u64 > scan.records {
                return Err(invalid("group interval outside station"));
            }
            boundaries.extend([(start as u64, 0), (end as u64, 0)]);
            groups.push(row);
        }
        if groups.len() as u64 != self.records {
            return Err(invalid("incomplete group vector"));
        }
        boundaries.sort_unstable();
        boundaries.dedup();
        Ok(LineGroups {
            fields: self.fields.clone(),
            axis: self.axis.clone(),
            groups,
            boundaries,
            next: 0,
        })
    }
}

impl LineGroups {
    pub(crate) fn advance(&mut self, source_index: u64, written: u64) {
        while let Some(boundary) = self.boundaries.get_mut(self.next) {
            if boundary.0 > source_index {
                break;
            }
            boundary.1 = written;
            self.next += 1;
        }
    }

    pub(crate) fn write(
        mut self,
        writer: &mut E57Writer<File>,
        scan_guid: String,
        count: u64,
        sections: &mut GroupSections,
    ) -> Result<(), LoadError> {
        self.advance(u64::MAX, count);
        let prefix = |source: i64| {
            self.boundaries
                .binary_search_by_key(&(source as u64), |b| b.0)
                .map_err(|_| invalid("missing group boundary"))
                .and_then(|index| {
                    i64::try_from(self.boundaries[index].1)
                        .map_err(|_| invalid("output index exceeds the E57 integer range"))
                })
        };
        for row in &mut self.groups {
            let start = prefix(row[1])?;
            let end = prefix(row[1] + row[2])?;
            row[1] = start;
            row[2] = end - start;
            for field in &mut self.fields {
                field.min = field.min.min(row[field.slot]);
                field.max = field.max.max(row[field.slot]);
            }
        }
        // e57 exposes its compressed-vector writer through add_pointcloud.
        // Write three integer streams with it. At XML finalization their
        // descriptor becomes this station's groups, with the real field names.
        let guid = uuid::Uuid::new_v4().to_string();
        // A constant-only prototype has zero bits per record. The crate's
        // packet writer needs at least one bit to size each data packet.
        if self.fields.iter().all(|f| f.min == f.max) {
            let field = &mut self.fields[0];
            if field.max == i64::MAX {
                field.min -= 1;
            } else {
                field.max += 1;
            }
        }
        let prototype = self.fields.iter().map(IntegerField::record).collect();
        let mut group_writer = writer.add_pointcloud(&guid, prototype)?;
        for row in self.groups {
            group_writer.add_point(
                self.fields
                    .iter()
                    .map(|field| RecordValue::Integer(row[field.slot]))
                    .collect(),
            )?;
        }
        group_writer.finalize()?;
        sections.0.insert(guid, (scan_guid, self.axis));
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct GroupSections(HashMap<String, (String, String)>);

impl GroupSections {
    pub(crate) fn attach(&self, xml: String) -> e57::Result<String> {
        if self.0.is_empty() {
            return Ok(xml);
        }
        let missing = || e57::Error::Invalid {
            desc: "missing generated E57 group descriptor".into(),
            source: None,
        };
        let doc = roxmltree::Document::parse(&xml).map_err(|_| missing())?;
        let data = child(doc.root_element(), "data3D").ok_or_else(missing)?;
        let by_guid: HashMap<_, _> = data
            .children()
            .filter(Node::is_element)
            .filter_map(|n| Some((child(n, "guid")?.text()?, n)))
            .collect();
        let mut edits = Vec::new();
        for (carrier, (owner, axis)) in &self.0 {
            let holder = *by_guid.get(carrier.as_str()).ok_or_else(missing)?;
            let station = *by_guid.get(owner.as_str()).ok_or_else(missing)?;
            let vector = child(holder, "points").ok_or_else(missing)?;
            let mut groups = xml[vector.range()]
                .replace("<points ", "<groups ")
                .replace("</points>", "</groups>");
            for (from, to) in AXES.iter().zip(FIELDS) {
                groups = groups
                    .replace(&format!("<{from} "), &format!("<{to} "))
                    .replace(&format!("</{from}>"), &format!("</{to}>"));
            }
            let at = child(station, "points").ok_or_else(missing)?.range().start;
            let block = format!(
                r#"<pointGroupingSchemes type="Structure"><groupingByLine type="Structure"><idElementName type="String">{axis}</idElementName>{groups}</groupingByLine></pointGroupingSchemes>"#
            );
            edits.push((at..at, block));
            edits.push((holder.range(), String::new()));
        }
        edits.sort_unstable_by_key(|(range, _)| range.start);
        let mut result = String::with_capacity(xml.len());
        let mut last = 0;
        for (range, text) in edits {
            result.push_str(&xml[last..range.start]);
            result.push_str(&text);
            last = range.end;
        }
        result.push_str(&xml[last..]);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtered_line_groups_keep_empty_rows_columns_and_stations() {
        // libE57Format fixture: two six-point scans, grouped by row then by
        // column. The source prototype orders count before start and ID.
        let fixture =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/line-groups.e57");
        let cloud = crate::open(&fixture, 12).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let layer = dir.path().join("layer.e57");
        crate::export_where(&cloud, &layer, crate::ExportFormat::E57, 2, |i, _| {
            i == 0 || i == 3
        })
        .unwrap();
        let scene = dir.path().join("scene.e57");
        crate::scene_export::write_e57_scene(
            &[crate::scene_export::SceneSource {
                cloud: &cloud,
                transform: Default::default(),
            }],
            &scene,
            true,
            &mut |_, i, _| i == 0 || i == 3,
            &mut |_, _| Ok(()),
        )
        .unwrap();
        for path in [layer, scene] {
            let mut reader = crate::e57_points::open_reader(&path).unwrap();
            let scans = reader.pointclouds();
            assert_eq!(scans.len(), 2);
            let descriptors = descriptors(reader.xml()).unwrap();
            let read = |i: usize, reader: &mut Reader| {
                descriptors[i]
                    .as_ref()
                    .unwrap()
                    .read(reader, &scans[i])
                    .unwrap()
            };
            let rows = read(0, &mut reader);
            assert_eq!(rows.axis, "rowIndex");
            assert_eq!(
                rows.groups,
                [[0, 0, 1], [1, 1, 0], [2, 1, 1], [3, 2, 0], [4, 2, 0]]
            );
            let columns = read(1, &mut reader);
            assert_eq!(columns.axis, "columnIndex");
            assert_eq!(
                columns.groups,
                [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0], [4, 0, 0]]
            );
        }
    }
}
