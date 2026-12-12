import base64
from datetime import datetime
from unittest import TestCase
from unittest.mock import patch

from utils import exam_thesis_utils as schedules


HTML = """
<dialog><section data-co-detail="examene"></section>
<section data-co-detail="teze"></section></dialog>
<script>
function setupExams() {
  const schedule = `
P-2611|2026-12-16|TIC|Teacher|11:00|214
invalid line
P-2612|2026-12-16|TIC|Teacher|08:00|215
`.trim();
}
function setupTeze() {
  // Published sessions
  const schedule = `
P-2611|2026-12-03|Informatica · subgrupa II|Teacher|2–4|310 / 311
`.trim();
}
</script>
"""


class EvaluationDialogTests(TestCase):
    now = datetime(2026, 12, 2)

    def test_encoded_script_after_invalid_script(self):
        page, script = HTML.split("<script>")
        encoded = base64.b64encode(script.split("</script>")[0].encode()).decode()
        html = page + (
            '<script src="data:text/javascript;base64,broken!"></script>'
            f'<script defer src="data:text/javascript;base64,{encoded}"></script>'
        )
        for kind in ("exam", "thesis"):
            with self.subTest(kind=kind):
                expected = schedules._dialog_events(HTML, kind, "P-2611", self.now)
                self.assertTrue(expected)
                self.assertEqual(schedules._dialog_events(html, kind, "P-2611", self.now), expected)

    def test_html_only_and_group_filter(self):
        with patch.object(schedules, "fetch_live_orar_html", return_value=HTML), patch.object(
            schedules, "discover_document_candidates", return_value=[]
        ), patch.object(schedules.odu, "_historic_availability_for_request", return_value={}):
            result = schedules.resolve_document_for_request("exam", "P-2611", self.now)
        self.assertTrue(result["available"])
        self.assertEqual(result["document"]["source"], "live_ceiti_html")
        self.assertEqual([row["time"] for row in result["events"]], ["11:00"])

    def test_thesis_slot_and_subgroup(self):
        rows = schedules._dialog_events(HTML, "thesis", "", self.now)
        self.assertEqual(len(rows), 1)
        row = rows[0]
        self.assertEqual((row["subject"], row["subgroup"]), ("Informatica", "2"))
        self.assertEqual((row["period"], row["periodLabel"], row["room"]), (2, "2–4", "310 / 311"))
        self.assertFalse(schedules._dialog_events(HTML, "thesis", "", datetime(2027, 6, 1)))

    def test_merge_preserves_pdf_only_sessions(self):
        rows = schedules._dialog_events(HTML, "exam", "", self.now)
        extra = dict(rows[0], time="13:00")
        payload = {"document": {}, "availableDocuments": [], "events": [rows[0], extra]}
        with patch.object(schedules, "fetch_live_orar_html", return_value=HTML):
            result = schedules._add_dialog_events(payload, "exam", "", self.now)
        self.assertEqual(len(result["events"]), 3)
        self.assertIn(extra, result["events"])
