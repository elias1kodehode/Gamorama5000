"""Regression fixtures for the proposed lexical policy."""
import json
from pathlib import Path
import unittest

from audit import analyze, components, decision, ROOT

POLICY = json.loads(Path(__file__).with_name("policy.json").read_text(encoding="utf-8"))
BASE = {
    "lib.rs": "mod application; pub mod ecs; pub mod physics; mod transform;\n"
              "pub use application::WindowConfig; pub use transform::Transform2d;\n",
    "application.rs": "pub struct WindowConfig;\n",
    "ecs/mod.rs": "",
    "physics/mod.rs": "pub mod runtime; pub struct PhysicsWorld2d;\n",
    "physics/runtime/mod.rs": "",
    "transform.rs": "pub struct Transform2d;\n",
    "rendering.rs": "",
}


def fixture(**files):
    return analyze({ROOT + path: text for path, text in (BASE | files).items()})


def violations(edges):
    return [(edge, outcome) for edge in edges if (outcome := decision(edge, POLICY))]


class CheckerTests(unittest.TestCase):
    def test_foundation_and_forward_dependencies_allowed(self):
        edges, _, _ = fixture(**{
            "ecs/mod.rs": "use std::collections::{self as maps, HashMap}; mod local;\n",
            "ecs/local.rs": "use super::*;\n",
            "physics/runtime/mod.rs": "use crate::{ecs as storage, Transform2d};\n"
                                     "fn build() { storage::World::new(); }\n",
        })
        self.assertFalse(violations(edges))
        self.assertTrue(any(e.category == "qualified-path" and e.target == "ECS" for e in edges))

    def test_forbidden_root_alias_inside_qualified_path(self):
        edges, _, _ = fixture(**{"ecs/mod.rs": "fn bad() { crate::WindowConfig::default(); }\n"})
        self.assertTrue(any(e.line == 1 and e.target == "Application/window"
                            for e, result in violations(edges) if result[0] == "error"))

    def test_forbidden_nested_import_with_alias_and_condition(self):
        edges, _, _ = fixture(**{
            "physics/mod.rs": '#[cfg(feature = "integration")]\n'
                              'use crate::{ecs::{self as store, World as Storage}};\n'
                              'fn bad() { store::World::new(); }\n',
        })
        findings = violations(edges)
        self.assertTrue(any(e.category == "import" and e.line == 2 and 'feature="integration"' in e.condition
                            for e, _ in findings))
        self.assertTrue(any(e.category == "qualified-path" and e.line == 3 for e, _ in findings))

    def test_report_backend_reexport_and_public_alias(self):
        edges, _, _ = fixture(**{
            "application.rs": "pub use winit::window::Window as ExternalWindow;\n"
                              "use wgpu::Device as GpuDevice;\n"
                              "pub fn device() -> GpuDevice { todo!() }\n"
                              "pub struct Leak { pub direct: wgpu::Queue }\n",
            "lib.rs": "pub use kira::Frame;\n",
        })
        findings = violations(edges)
        self.assertTrue(any(e.target == "winit" and result[0] == "error" for e, result in findings))
        self.assertTrue(any(e.target == "kira" and result[0] == "error" for e, result in findings))
        self.assertTrue(any(e.target == "wgpu" and e.line == 3 and result[0] == "unresolved"
                            for e, result in findings))
        self.assertTrue(any(e.target == "wgpu" and e.line == 4 and result[0] == "unresolved"
                            for e, result in findings))

    def test_ignore_doc_prose_strings_and_inline_test_dependencies(self):
        edges, _, _ = fixture(**{
            "ecs/mod.rs": '/// crate::WindowConfig\n'
                          'const DOC: &str = r#"crate::WindowConfig"#;\n'
                          '\n#[cfg(test)]\nmod tests { use crate::WindowConfig; }\n',
        })
        self.assertFalse(violations(edges))
        self.assertEqual([5], [e.line for e in edges
                               if e.source == "ECS" and e.target == "Application/window"])

    def test_unknown_local_path_remains_visible(self):
        _, _, unresolved = fixture(**{"application.rs": "use crate::invented::Thing;\n"})
        self.assertEqual(unresolved, [(ROOT + "application.rs", 1, "crate::invented::Thing")])

    def test_component_detection(self):
        self.assertEqual(
            components({"x", "y", "z", "w"}, {("x", "y"), ("y", "z"), ("z", "x"), ("w", "x")}),
            [["x", "y", "z"]],
        )


if __name__ == "__main__":
    unittest.main()
