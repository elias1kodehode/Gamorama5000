"""Prepare a disposable copy of the production renderer at the reviewed revision."""
from hashlib import sha256
from pathlib import Path
import json
import shutil
import subprocess
import zipfile

ROOT = Path(__file__).resolve().parents[3]
HERE = Path(__file__).resolve().parent
COPY = ROOT / "target/011a-native-src"
REV = "7c73295d77ef83c84d21355ee5aebcaecdd699ae"
EVIDENCE = ROOT / "evidence/011a/native"


def replace(text, old, new):
    if text.count(old) != 1:
        raise ValueError(f"Unexpected match count for {old!r}")
    return text.replace(old, new)


def main():
    COPY.mkdir(parents=True, exist_ok=True)
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    archive = COPY / "baseline.zip"
    subprocess.run(["git", "archive", "--format=zip", "-o", archive, REV, "Cargo.toml", "Cargo.lock",
                    "crates", "sandbox", "benchmark", "experiments/ecs", "third_party"], cwd=ROOT, check=True)
    with zipfile.ZipFile(archive) as z:
        z.extractall(COPY)
    renderer = COPY / "crates/engine/src/rendering.rs"
    (COPY / "crates/engine/src/rendering").mkdir(exist_ok=True)
    for name in ("presentation.rs", "composite.wgsl"):
        shutil.copyfile(HERE / name, renderer.parent / "rendering" / name)
    shutil.copyfile(HERE / "main.rs", COPY / "benchmark/src/main.rs")
    source = renderer.read_text(encoding="utf-8")
    source = replace(source, "mod sprites;", "mod sprites;\nmod presentation;")
    source = replace(source, "    gpu_error: Arc<OnceLock<String>>,", "    lab: presentation::Presentation,\n    gpu_error: Arc<OnceLock<String>>,")
    source = replace(source, "        let renderer = Self {", """        let lab = presentation::Presentation::new(&device, pipeline_format);
        let info = adapter.get_info();
        println!("hardware,{:?}; limits={}; format={:?}; features={:?}", info, device.limits().max_texture_dimension_2d, pipeline_format, device.features());
        for m in window.available_monitors() {
            println!("monitor,{:?},{:?},{:?},{},{:?}",m.name(),m.position(),m.size(),m.scale_factor(),m.refresh_rate_millihertz());
        }
        let renderer = Self {
            lab,""")
    source = replace(source, "        self.surface.configure(&self.device, &config);", """        if self.lab.capture_enabled() {
            if !self.surface.get_capabilities(&self.adapter).usages.contains(wgpu::TextureUsages::COPY_SRC) {
                return Err("Surface COPY_SRC unavailable for photographic run".into());
            }
            config.usage |= wgpu::TextureUsages::COPY_SRC;
        }
        println!("surface,{}x{},dpi={},present={:?},format={:?},alpha={:?},monitor={:?}", size.width,size.height,
            self.window.scale_factor(),config.present_mode,config.format,config.alpha_mode,self.window.current_monitor().and_then(|m|m.name()));
        self.surface.configure(&self.device, &config);""")
    source = replace(source, "            self.pipeline_format = config.format;", """            self.pipeline_format = config.format;
            self.lab = presentation::Presentation::new(&self.device, config.format);""")
    source = replace(source, "        let logical = size.to_logical::<f32>(self.window.scale_factor());\n        let viewport = (logical.width, logical.height);",
                     "        let viewport = (800.0, 600.0);")
    source = replace(source, "        let mixed = drawing.has_sprites();", """        self.lab.ensure_target(&self.device, [frame.texture.width(),frame.texture.height()])?;
        let mixed = drawing.has_sprites();""")
    source = replace(source, "        self.window.pre_present_notify();", """        if self.lab.capture_due() {
            presentation::capture(&self.device,&self.queue,&frame.texture,self.lab.number)?;
        }
        self.window.pre_present_notify();""")
    source = replace(source, "        self.frames_presented += 1;", """        self.lab.number += 1;
        if self.lab.capture_enabled() {
            if self.lab.number==20 { let _=self.window.request_inner_size(PhysicalSize::new(601,801)); }
            if self.lab.number==50 {
                if let Some(m) = self.window.available_monitors().find(|m| Some(m)!=self.window.current_monitor().as_ref()) {
                    let p=m.position();
                    self.window.set_outer_position(winit::dpi::PhysicalPosition::new(p.x+48,p.y+48));
                }
                let _=self.window.request_inner_size(PhysicalSize::new(961,641));
            }
        }
        self.frames_presented += 1;""")
    source = replace(source, "        let target = frame.texture.create_view(&Default::default());",
                     "        let target = frame.texture.create_view(&Default::default());\n        let size = [frame.texture.width(),frame.texture.height()];")
    source = replace(source, "                    view: &target,", "                    view: self.lab.world_target(&target),")
    source = replace(source, "            if mixed {\n                self.encode_batches", "            presentation::set_rect(&mut pass,self.lab.world_rect(size));\n            if mixed {\n                self.encode_batches")
    source = replace(source, "        }\n        self.check_error()?;\n        Ok(encoder.finish())", """            self.lab.direct_overlay(&mut pass, size);
        }
        self.lab.finish(&mut encoder,&target,size);
        self.check_error()?;
        Ok(encoder.finish())""")
    renderer.write_text(source, encoding="utf-8")
    # Reformat the instrumented copy; original first-party source and lock stay immutable.
    subprocess.run(["rustfmt","--edition","2024",str(renderer),str(COPY / "benchmark/src/main.rs")], check=True)
    manifest = {"revision": REV, "copy": "target/011a-native-src",
                "changes": {str(p.relative_to(COPY).as_posix()):sha256(p.read_bytes()).hexdigest() for p in (
                    renderer, renderer.parent/"rendering/presentation.rs",renderer.parent/"rendering/composite.wgsl",
                    COPY/"benchmark/src/main.rs",COPY/"Cargo.lock")}}
    (EVIDENCE/"copy-manifest.json").write_text(json.dumps(manifest,indent=2)+"\n",encoding="utf-8")


if __name__=="__main__":
    main()
