# Lab dataset manifests

Deserialize a JSON `DatasetRecord`, then pass it and two local file paths to
`DatasetCatalog::register`. A record contains the dataset ID, the lowercase
SHA-256 digests of the dataset and its provenance, and a half-open coverage
window in Unix milliseconds. The caller declares coverage. The catalog checks
the bytes and window shape and has no downloader or venue-specific parser.

Hash the source files as-is, including whitespace and trailing newlines in
`docs/experiments/*-provenance.json`. Paths are local inputs and do not enter
the manifest. Registered IDs cannot be replaced within a catalog. Call
`verify` to check the files again at use time if they may have changed.

Select registered IDs with `snapshot`. Version 1 hashes the UTF-8 bytes of
compact JSON with lexically sorted keys and records ordered by dataset ID.
The manifest binds the exact declared metadata and hashes. The caller must
retain the manifest and source bytes for replay since the current catalog
lives in memory. A snapshot provides no evidence of prospective collection,
an untouched holdout, or eligibility for live execution.
