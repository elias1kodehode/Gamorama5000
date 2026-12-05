"""Reuse the full 011G validation matrix and add the 011G.1 focused cases."""

from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "native-presentation-lab"))
import checks

ROOT = Path("evidence/011g1")
BASE = "e301b1e5aac475f5c87eac668a407d26b926b23e"
checks.ROOT = ROOT
checks.BASE = BASE
checks.CHECKS |= {
    "panels": "cargo test --locked --offline -p gamorama5000-engine --features text --lib panel",
    "pointer": "cargo test --locked --offline -p gamorama5000-engine --lib presentation::pointer::",
    "offscreen": "cargo test --locked --offline -p gamorama5000-engine --lib offscreen::",
}

if __name__ == "__main__":
    checks.main()
