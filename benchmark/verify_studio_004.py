"""Use unchanged compatibility gates and pinned physics binaries."""
import sys
import verify_native_input as v
v.OUT=v.ROOT/"evidence/studio-004"
v.OUT.mkdir(parents=True,exist_ok=True)
if __name__=="__main__":
    if sys.argv[1]=="gates":
        v.gates()
    elif sys.argv[1]=="replay":
        v.replay()
    elif sys.argv[1]=="physics":
        assert v.run_gate(["build",*v.LOCKED,"-p",v.ENGINE,"--examples","--release","--all-features"],v.OUT/"examples.log")["exit"]==0
        v.replay()

    elif sys.argv[1]=="audit":
        import json
        import csv
        import hashlib
        import re

        def read(name):
            return json.loads((v.OUT/name).read_bytes())

        def digest(file):
            return hashlib.sha256(file.read_bytes()).hexdigest()

        def trace_digest(scene):
            result=0xcbf29ce484222325
            for b in scene.read_bytes():
                result=((result^b)*0x100000001b3)&0xffffffffffffffff
            return f"{result:016x}"

        gates=read("gates/results.json")
        assert len(gates)==len(v.GATES) and all(g["exit"]==0 for g in gates.values())
        pinned=read("replay/summary.json")
        assert all(g["byte_identical"] for g in pinned.values())
        for name, data in pinned.items():
            if name != "standard":
                for build in ("baseline","candidate"):
                    assert digest(v.OUT/f"replay/{name}-{build}.csv")==data["sha256"]
        assert digest(v.OUT/"replay/rotation-causal.csv")==pinned["rotation"]["sha256"]
        observations=read("native/observations.json")
        assert observations["sha256"]==read("native/components/verified.json")["sha256"]
        assert observations["sha256"]==digest(v.ROOT/"target/release/gamorama5000-sandbox.exe")
        assert observations["digests"][0]==trace_digest(v.OUT/"native/authored.scene")
        assert observations["digests"][11]==trace_digest(v.OUT/"native/from-empty.scene")
        trace=(v.OUT/"native/events.log").read_text(encoding="utf8")
        for event in ("commit-gesture","row","place","save-failed","replaced","reload",
                      "Stop","Step","Impulse","runtime-pick","close","Keep","Leave","saved"):
            assert f"studio,{event}," in trace
        comparisons={}
        for case in ["scalability-legacy","scalability-causal","parallel-solver","parallel-both"]:
            def rows(build):
                file=v.OUT/f"replay/{case}-{build}.csv"
                with file.open() as stream:
                    return list(csv.DictReader(stream))
            old,new=rows("baseline"),rows("candidate")
            keys=(set(old[0])-{"step_ns"} if case.startswith("scalability") else
                {"commit","digest","outcome","impacts","angular_samples","batches","ccd_work"})
            assert len(old)==len(new)==(546 if case.startswith("scalability") else 64)
            assert all(a[k]==b[k] for a,b in zip(old,new) for k in keys)
            comparisons[case]=dict(rows=len(new),matched=sorted(keys))
        for name in ["dialogs","groups","large"]:
            assert read(f"native/{name}.json")["sha256"]==observations["sha256"]
        dialogs=read("native/dialogs.json")["results"]
        assert len(dialogs)==10 and all(d["owned"] and d["focus_recovered"] for d in dialogs)
        assert sum(d["stationary"] for d in dialogs)==4
        assert read("native/large.json")["failed_open_retained_draft"]
        for name,event in [("browser","dialog-folder"),("groups","reject-gesture"),("reopen","Load failed")]:
            assert event in (v.OUT/f"native/{name}.log").read_text(encoding="utf8")
        sealed=(v.OUT/"first-hashes.txt").read_text(encoding="utf-8-sig").splitlines()
        assert len(sealed)==17
        for line in sealed:
            expected,filename=line.split(maxsplit=1)
            assert digest(v.OUT/"first"/filename)==expected.lower()
        def outcomes(name):
            return [row for row in (v.OUT/name).read_bytes().splitlines() if row.startswith(b"outcome,")]
        reference=outcomes("group-reference.log")
        assert len(reference)==60 and reference==outcomes("group-matrix.log")

        inputs=[*v.ROOT.glob("sandbox/src/studio/*.rs"),*v.ROOT.glob("sandbox/assets/studio/*")]
        previous=v.ROOT/"evidence/native-input-lifecycle/baseline/binaries.csv"
        if previous.is_file():
            binary_hashes={}
            raw=previous.read_bytes()
            codec="utf16" if raw.startswith((b"\xff\xfe",b"\xfe\xff")) else "utf-8-sig"
            for entry in csv.DictReader(raw.decode(codec).splitlines()):
                name=v.Path(entry["Path"]).name
                old=digest(v.BASELINE/name)
                assert old==entry["Hash"].lower()
                if name.startswith("physics_"):
                    binary_hashes[name]=dict(baseline=old,candidate=digest(v.CANDIDATE/name))
            assert len(binary_hashes)==15
            (v.OUT/"replay/binaries.json").write_text(json.dumps(binary_hashes,indent=2)+"\n")
        audit=dict(gates=gates,pinned=pinned,comparisons=comparisons,
                   release=observations["sha256"],
                   commits=len(re.findall(r"^studio,commit-gesture,",trace,re.M)),
                   sources={p.relative_to(v.ROOT).as_posix():digest(p) for p in sorted(inputs)})
        (v.OUT/"audit.json").write_text(json.dumps(audit,indent=2)+"\n",encoding="utf8")
        print("Verified",len(inputs),"inputs and",len(gates),"gates")
