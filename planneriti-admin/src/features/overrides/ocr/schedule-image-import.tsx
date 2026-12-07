import { ScanLine } from "lucide-react";
import { useEffect, useRef, useState, type ChangeEvent } from "react";

import { Button } from "@/components/ui/button";

import { displayDate } from "../dates";
import type { ScheduleScan } from "./parse";

type ImportState =
  | { status: "idle" }
  | { status: "processing"; progress: number | undefined }
  | { status: "review"; scan: ScheduleScan }
  | { status: "applied"; count: number }
  | { status: "error"; message: string };

interface ScheduleImageImportProps {
  lockedDate?: string;
  hasPeriods: boolean;
  onApply: (scan: ScheduleScan) => void;
}

export function ScheduleImageImport({ lockedDate, hasPeriods, onApply }: ScheduleImageImportProps) {
  const input = useRef<HTMLInputElement>(null);
  const active = useRef<AbortController | null>(null);
  const [state, setState] = useState<ImportState>({ status: "idle" });

  useEffect(() => () => active.current?.abort(), []);

  async function chooseImage(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;

    active.current?.abort();
    const controller = new AbortController();
    active.current = controller;
    setState({ status: "processing", progress: undefined });

    try {
      const { recognizeSchedule } = await import("./recognize");
      const scan = await recognizeSchedule(file, controller.signal, (progress) => {
        if (!controller.signal.aborted) setState({ status: "processing", progress });
      });
      if (controller.signal.aborted) return;
      if (!scan.periods.length) {
        setState({ status: "error", message: "No readable periods found. Try a clearer image that includes the full schedule." });
      } else {
        setState({ status: "review", scan });
      }
    } catch (error) {
      if (!controller.signal.aborted) {
        setState({ status: "error", message: error instanceof Error ? error.message : "Could not scan the image." });
      }
    } finally {
      if (active.current === controller) active.current = null;
    }
  }

  const processing = state.status === "processing";

  return (
    <section className="ocr-import" aria-label="Schedule image import">
      <div className="ocr-heading">
        <span className="ocr-icon"><ScanLine size={18} aria-hidden /></span>
        <div>
          <h3>Fill from image</h3>
          <p className="field-help">Read the date and period times from a CEITI schedule.</p>
        </div>
        <input ref={input} type="file" accept="image/png,image/jpeg,image/webp,image/avif,image/bmp"
          aria-label="Schedule image" hidden onChange={(event) => void chooseImage(event)} />
        {processing ? (
          <Button type="button" variant="outline" onClick={() => {
            active.current?.abort();
            setState({ status: "idle" });
          }}>Cancel scan</Button>
        ) : (
          <Button type="button" variant="outline" onClick={() => input.current?.click()}>Choose image</Button>
        )}
      </div>

      {state.status === "processing" && (
        <p className="field-help" role="status">
          {state.progress === undefined ? "Preparing image recognition…" : `Reading schedule… ${state.progress}%`}
        </p>
      )}
      {state.status === "error" && <p className="field-error" role="alert">{state.message}</p>}
      {state.status === "applied" && (
        <p className="field-help" role="status">Filled {state.count} {state.count === 1 ? "period" : "periods"}. Review before saving.</p>
      )}
      {state.status === "review" && (
        <ScanReview scan={state.scan} lockedDate={lockedDate} hasPeriods={hasPeriods} onApply={() => {
          onApply(state.scan);
          setState({ status: "applied", count: state.scan.periods.length });
        }} />
      )}
    </section>
  );
}

function ScanReview({ scan, lockedDate, hasPeriods, onApply }: {
  scan: ScheduleScan;
  lockedDate?: string;
  hasPeriods: boolean;
  onApply: () => void;
}) {
  const dateMismatch = !!(lockedDate && scan.date && lockedDate !== scan.date);
  const { periods, unreadableRows } = scan;
  return (
    <div className="ocr-review">
      <p className="ocr-review-date" role="status">
        {scan.date ? displayDate(scan.date, "EEEE, MMMM d, yyyy") : "No readable date found"}
      </p>
      <ol className="ocr-periods" aria-label="Detected periods">
        {periods.map((period) => (
          <li key={period.id}><span>Period {period.id + 1}</span><strong>{period.start_time}–{period.end_time}</strong></li>
        ))}
      </ol>
      {unreadableRows > 0 && (
        <p className="field-help">{unreadableRows} {unreadableRows === 1 ? "period row was" : "period rows were"} skipped. Check the image for missing periods.</p>
      )}
      {dateMismatch ? (
        <p className="field-error" role="alert">This image is for a different date. Open its override to import these periods.</p>
      ) : (
        <div className="ocr-review-actions">
          <p className="field-help">
            {!scan.date && !lockedDate ? "Enter the date after filling the periods." :
              hasPeriods ? "Filling replaces the period rows in this draft." : "Review the times against the image."}
          </p>
          <Button type="button" onClick={onApply}>Fill schedule</Button>
        </div>
      )}
    </div>
  );
}
