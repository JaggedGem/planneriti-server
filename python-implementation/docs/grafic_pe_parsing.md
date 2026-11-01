# Grafic PE parsing

`utils/grafic_pe_utils.py` parses the single-page Excel-exported academic
calendar with `pdfplumber`. The shared document cache stores the grouped,
run-length-encoded result under the annual academic-year key, so PDF parsing
only happens after a cache miss, source-validator change, or parser-version
bump.

## Break classification

Blank cells inside the active academic year normally mean teaching. The
2025-2026 source explicitly marks the winter inter-semester vacation with
`V`: weeks 18-19 for regular/dual groups and weeks 17-19 for evening groups.
The parser classifies that winter `V` run as `inter_semester_break` with
`confidence: explicit`. It does not infer the long blank run after it as a
break; those weeks remain teaching.

The final blank run after a group's last explicit activity is classified as
`summer_break`. The last activity can be an exam, practice, qualification
exam, dual-employer training, or another explicit source code. Summer break
is inferred because the PDF leaves those cells blank, and its `endDate` is
extended to August 31, the day before the next academic year starts.

Review both winter placement and the final explicit activity against each new
year's PDF before changing the parser version.

## Group-label edge cases

The 2025-2026 file contains ranges, comma lists, mixed prefixes, suffixes on
only the final range item, trailing commas, and the malformed range
`P-2241 - P2243r`. Update `_expand_group_label` tests before extending its
accepted formats.

The month headings are merged Excel cells and do not always align with the
week's Monday when a week crosses a month boundary. Date reconstruction uses
the sequential day ranges, anchored to September of the academic start year,
rather than trusting each sparse month heading as a column boundary.
