import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import ezdxf
import laspy
import numpy as np

import dxf_reference


class ScanDistanceTest(unittest.TestCase):
    def test_3dface_keeps_triangle_and_splits_quad_on_first_to_third_corner(self):
        triangle = [(10, 0, 0), (11, 0, 0), (11, 1, 0)]
        quad = [(20, 0, 0), (21, 0, 0), (21, 1, 1), (20, 1, 0)]
        with tempfile.TemporaryDirectory() as directory:
            drawing = Path(directory) / "faces.dxf"
            doc = ezdxf.new()
            doc.modelspace().add_3dface(triangle)
            doc.modelspace().add_3dface(quad)
            doc.saveas(drawing)
            positions, faces = dxf_reference.triangles(drawing)
        np.testing.assert_array_equal(positions[faces], [
            triangle, quad[:3], [quad[0], quad[2], quad[3]],
        ])

    def test_3dface_requires_three_explicit_corners(self):
        drawing_header = "0\nSECTION\n2\nENTITIES\n0\n3DFACE\n"
        first_two = "10\n2\n20\n3\n11\n4\n21\n3\n"
        third = "12\n2\n22\n5\n"
        drawing_end = "0\nENDSEC\n0\nEOF\n"
        with tempfile.TemporaryDirectory() as directory:
            drawing = Path(directory) / "triangle.dxf"
            drawing.write_text(drawing_header + first_two + third + drawing_end)
            positions, faces = dxf_reference.triangles(drawing)
            np.testing.assert_array_equal(positions[faces], [[(2, 3, 0), (4, 3, 0), (2, 5, 0)]])
            drawing.write_text(drawing_header + first_two + drawing_end)
            with self.assertRaisesRegex(ValueError, "Incomplete 3DFACE"):
                dxf_reference.triangles(drawing)

    def test_global_percentile_with_single_point_last_batch(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            doc = ezdxf.new()
            with doc.modelspace().add_mesh().edit_data() as mesh:
                mesh.vertices = [(207000, 475000, 100), (207003, 475000, 100), (207000, 475003, 100)]
                mesh.faces = [(0, 1, 2)]
            drawing = root / "terrain.dxf"
            doc.saveas(drawing)

            header = laspy.LasHeader(point_format=3, version="1.2")
            header.scales = np.array([0.002, 0.005, 0.001])
            header.offsets = np.array([207000.0, 475000.0, 100.0])
            scan = laspy.LasData(header)
            scan.X = np.full(21, 125)
            scan.Y = np.full(21, 50)
            scan.Z = np.array([1000] * 19 + [-9000] * 2)
            for extension in ("las", "laz"):
                with self.subTest(extension=extension):
                    path = root / f"survey.{extension}"
                    scan.write(path)
                    with patch.object(dxf_reference, "LAS_BATCH_POINTS", 20):
                        result = dxf_reference.measure(path, drawing)
                    self.assertEqual(result["samples"], 21)
                    self.assertEqual(result["p95"], 9)
                    self.assertEqual(result["max"], 9)
                    self.assertAlmostEqual(result["mean"], 37 / 21)
