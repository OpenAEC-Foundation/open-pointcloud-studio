"""Check the three integer fields in an E57 line-group table using libE57Format."""
import argparse
from pathlib import Path

import numpy as np
from pye57 import E57, libe57


def read_groups(file, index):
    scan = file.get_header(index)
    line = libe57.StructureNode(scan.node.get("pointGroupingSchemes/groupingByLine"))
    axis = libe57.StringNode(line.get("idElementName")).value()
    groups = libe57.CompressedVectorNode(line.get("groups"))
    buffers = libe57.VectorSourceDestBuffer()
    columns = []
    for key in ("idElementValue", "startPointIndex", "pointCount"):
        # Explicit signed long long buffer, including on platforms where
        # numpy.int64 uses the C long buffer format.
        column = np.empty(groups.childCount(), dtype="q")
        columns.append(column)
        if column.size:
            buffers.append(libe57.SourceDestBuffer(file.image_file, key, column, len(column), True))
    if groups.childCount():
        reader = groups.reader(buffers)
        try:
            assert reader.read() == groups.childCount()
        finally:
            reader.close()
    return axis, columns


def verify(source, output, half, copies):
    with E57(str(source)) as before, E57(str(output)) as after:
        assert after.scan_count == copies * before.scan_count
        total_groups = total_points = empty_groups = 0
        for station in range(after.scan_count):
            index = station % before.scan_count
            if index == 0:
                ordinal = 0
            count = before.get_header(index).point_count
            axis, (ids, starts, lengths) = read_groups(before, index)
            actual_axis, (actual_ids, actual_starts, actual_lengths) = read_groups(after, station)
            assert axis == actual_axis
            # Studio's 50% Thin retains odd zero-based ordinals across stations.
            def retained_before(locations):
                return (locations + ordinal % 2) // 2 if half else locations

            np.testing.assert_array_equal(actual_ids, ids)
            np.testing.assert_array_equal(actual_starts, retained_before(starts))
            np.testing.assert_array_equal(actual_lengths, retained_before(starts + lengths) - actual_starts)
            assert after.get_header(station).point_count == retained_before(count)
            if after.get_header(station).point_count:
                point_ids = after.read_scan_raw(station, ignore_unsupported_fields=True)[axis]
                for ident, start, length in zip(actual_ids, actual_starts, actual_lengths):
                    assert 0 <= start <= start + length <= len(point_ids)
                    assert (point_ids[start:start + length] == ident).all()
            total_groups += len(ids)
            empty_groups += int(np.count_nonzero(actual_lengths == 0))
            total_points += after.get_header(station).point_count
            ordinal += count
    print(f"{total_points} points, {total_groups} groups, {empty_groups} empty groups")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--half", action="store_true", help="expect a 50 percent Thin operation")
    parser.add_argument("--copies", type=int, default=1, help="number of copies of the source in a merged output")
    args = parser.parse_args()
    if args.copies < 1:
        parser.error("--copies must be positive")
    verify(args.source, args.output, args.half, args.copies)
