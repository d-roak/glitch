import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def test_repository_map_covers_existing_crates_and_top_level_paths() -> None:
    repository_map = (ROOT / "docs/guide/contributing/repository-map.md").read_text()
    paths = {path.rstrip("/") for path in re.findall(r"`([^`\n]+)`", repository_map)}
    missing = {path for path in paths if not (ROOT / path).exists()}
    assert not missing, f"Repository map points to missing paths: {sorted(missing)}"

    crates = {str(manifest.parent.relative_to(ROOT)) for manifest in (ROOT / "crates").glob("*/Cargo.toml")}
    required = crates | {"docs", "golden", "provenance", "python"}
    assert required <= paths, f"Repository map omits: {sorted(required - paths)}"
