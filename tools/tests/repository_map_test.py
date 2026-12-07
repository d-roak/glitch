import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def test_repository_map_covers_existing_crates_and_top_level_paths() -> None:
    agents = (ROOT / "AGENTS.md").read_text()
    repository_map = agents.split("## Repository map\n", 1)[1].split("\n## ", 1)[0]
    paths = {path.rstrip("/") for path in re.findall(r"`([^`\n]+)`", repository_map)}
    missing = {path for path in paths if not (ROOT / path).exists()}
    assert not missing, f"Repository map points to missing paths: {sorted(missing)}"

    crates = {str(manifest.parent.relative_to(ROOT)) for manifest in (ROOT / "crates").glob("*/Cargo.toml")}
    required = crates | {"docs", "golden", "provenance", "python"}
    assert required <= paths, f"Repository map omits: {sorted(required - paths)}"
