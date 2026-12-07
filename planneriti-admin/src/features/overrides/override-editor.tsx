import { useMutation, useQuery } from "@tanstack/react-query";
import { Plus, Trash2 } from "lucide-react";
import { useId, useState, type FormEvent } from "react";

import { Loading, RequestError } from "@/components/admin/feedback";
import { Button } from "@/components/ui/button";
import {
  Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle,
} from "@/components/ui/dialog";

import { createOverride, overrideDetailOptions, updateOverride } from "./api";
import { displayDate } from "./dates";
import type { ScheduleScan } from "./ocr/parse";
import { ScheduleImageImport } from "./ocr/schedule-image-import";
import {
  maxPeriods, modeNames, modes, overrideInputSchema, overridePatch, periodId, sourceNames, sources, weekdays,
  type Override, type OverrideInput, type OverridePeriod,
} from "./schema";

export type EditorTarget = { id: number } | { date: string };

interface EditorProps {
  target: EditorTarget;
  onClose: () => void;
  onSaved: (override: Override) => void;
  restoreFocus: () => void;
}

export function OverrideEditor({ target, onClose, onSaved, restoreFocus }: EditorProps) {
  const editing = "id" in target;
  const detail = useQuery({
    ...overrideDetailOptions(editing ? target.id : 0),
    enabled: editing,
    refetchOnWindowFocus: false,
  });
  const [saving, setSaving] = useState(false);
  const [dirty, setDirty] = useState(false);
  const original = detail.data;

  function requestClose() {
    if (saving) return;
    if (!dirty || window.confirm("Discard unsaved changes?")) onClose();
  }

  return (
    <Dialog open onOpenChange={(open) => { if (!open) requestClose(); }}>
      <DialogContent className="override-dialog"
        showCloseButton={!saving}
        onPointerDownOutside={(event) => event.preventDefault()}
        onCloseAutoFocus={(event) => { event.preventDefault(); restoreFocus(); }}>
        <DialogHeader className="editor-heading">
          <DialogTitle>{editing ? "Edit override" : "New override"}</DialogTitle>
          <DialogDescription>
            {original ? displayDate(original.date, "EEEE, MMMM d, yyyy") : "Change the schedule for a specific date."}
          </DialogDescription>
        </DialogHeader>
        {editing && (detail.isPending || detail.isFetching && !detail.isFetchedAfterMount) ? (
          <Loading>Loading override…</Loading>
        ) : editing && detail.isError ? (
          <RequestError error={detail.error} retry={() => void detail.refetch()} />
        ) : (
          <OverrideForm
            original={original}
            date={editing ? original?.date ?? "" : target.date}
            onCancel={requestClose}
            onSaved={onSaved}
            onSaving={setSaving}
            onDirty={setDirty}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

const modeHelp = {
  modify: "Change individual periods in the regular schedule.",
  replace: "Use the periods below as the day's schedule, with an optional source.",
  empty: "Publish an empty schedule for the day.",
};

interface FormProps {
  original?: Override;
  date: string;
  onCancel: () => void;
  onSaved: (override: Override) => void;
  onSaving: (saving: boolean) => void;
  onDirty: (dirty: boolean) => void;
}

function OverrideForm({ original: initialOverride, date, onCancel, onSaved, onSaving, onDirty }: FormProps) {
  const prefix = useId();
  const [original] = useState(initialOverride);
  const [draft, setDraft] = useState(() => ({
    date,
    mode: original?.mode ?? "modify",
    reason: original?.reason ?? "",
    replace_weekday: original?.replace_weekday ?? null,
    recover_from_date: original?.recover_from_date ?? null,
    is_active: original?.is_active ?? true,
    source: original?.source ?? "manual",
  }));
  const [periods, setPeriods] = useState(() =>
    (original?.periods ?? []).map((period, key) => ({ key, ...period })),
  );
  const [nextKey, setNextKey] = useState(periods.length);
  const [removals, setRemovals] = useState(original?.removals.map((id) => id + 1).join(", ") ?? "");
  const [errors, setErrors] = useState<Record<string, string>>({});
  const save = useMutation({
    mutationFn: (values: OverrideInput) => {
      if (!original) return createOverride(values);
      const patch = overridePatch(original, values);
      return Object.keys(patch).length ? updateOverride(original.id, patch) : Promise.resolve(original);
    },
    onSuccess: (result) => onSaved(result),
    onSettled: () => onSaving(false),
  });

  function change<K extends keyof typeof draft>(field: K, value: (typeof draft)[K]) {
    onDirty(true);
    setDraft((current) => ({ ...current, [field]: value }));
  }

  function addPeriod() {
    const ids = new Set(periods.map((item) => item.id));
    let id = 0;
    while (ids.has(id)) id++;
    onDirty(true);
    setPeriods([...periods, { key: nextKey, id, start_time: "", end_time: "" }]);
    setNextKey(nextKey + 1);
  }

  function updatePeriod<K extends keyof OverridePeriod>(key: number, field: K, value: OverridePeriod[K]) {
    onDirty(true);
    setPeriods((current) => current.map((item) => item.key === key ? { ...item, [field]: value } : item));
  }

  function fillFromImage(scan: ScheduleScan) {
    onDirty(true);
    setDraft((current) => ({
      ...current,
      date: original?.date ?? scan.date ?? "",
      mode: !original || current.mode === "empty" ? "replace" : current.mode,
      source: "ocr",
    }));
    setPeriods(scan.periods.map((period, index) => ({ ...period, key: nextKey + index })));
    setNextKey(nextKey + scan.periods.length);
    setErrors({});
    save.reset();
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (save.isPending) return;

    const removedIds = removals.trim() === "" ? [] : removals.split(",").map((entry) => {
      const value = entry.trim();
      return /^\d+$/.test(value) ? Number(value) - 1 : NaN;
    });
    const schedule = draft.mode === "empty" ? {
      replace_weekday: original?.replace_weekday ?? null,
      recover_from_date: original?.recover_from_date ?? null,
      periods: original?.periods ?? [],
      removals: original?.removals ?? [],
    } : { periods, removals: removedIds };
    const parsed = overrideInputSchema.safeParse({ ...draft, ...schedule });
    if (!parsed.success) {
      const fieldErrors: Record<string, string> = {};
      for (const issue of parsed.error.issues) {
        const name = issue.path[0] === "removals" ? "removals" : issue.path.join(".");
        fieldErrors[name] ??= name === "removals" && removedIds.some((id) => !periodId.safeParse(id).success)
          ? "Enter period numbers from 1 to 65,536, separated by commas."
          : issue.message;
      }
      setErrors(fieldErrors);
      const visibleField = Object.keys(fieldErrors).find((name) => document.getElementById(`${prefix}-${name}`));
      if (visibleField) document.getElementById(`${prefix}-${visibleField}`)?.focus();
      return;
    }

    setErrors({});
    onSaving(true);
    save.mutate(parsed.data);
  }

  function field(name: string) {
    return {
      id: `${prefix}-${name}`,
      "aria-invalid": !!errors[name],
      "aria-describedby": errors[name] ? `${prefix}-${name}-error` : undefined,
    };
  }

  function fieldError(name: string) {
    return errors[name] && <span className="field-error" id={`${prefix}-${name}-error`}>{errors[name]}</span>;
  }

  return (
    <form className="editor-form" noValidate onSubmit={submit}>
      <div className="editor-body">
        <fieldset disabled={save.isPending}>
          <ScheduleImageImport lockedDate={original?.date} hasPeriods={periods.length > 0} onApply={fillFromImage} />
          <div className="form-columns">
            <div className="form-field">
              <label htmlFor={field("date").id}>Date</label>
              <input {...field("date")} className="field-control" type="date" min="0001-01-01" max="9999-12-31"
                required readOnly={!!original} value={draft.date} onChange={(event) => change("date", event.target.value)} />
              {fieldError("date")}
            </div>
            <div className="form-field">
              <label htmlFor={field("mode").id}>Override type</label>
              <select {...field("mode")} className="field-control" value={draft.mode}
                aria-describedby={`${prefix}-mode-description`}
                onChange={(event) => change("mode", event.target.value as OverrideInput["mode"])}>
                {modes.map((mode) => <option key={mode} value={mode}>{modeNames[mode]}</option>)}
              </select>
            </div>
          </div>
          <p className="field-help mode-description" id={`${prefix}-mode-description`}>{modeHelp[draft.mode]}</p>
          <div className="form-field">
            <label htmlFor={field("reason").id}>Reason <span className="optional">Optional</span></label>
            <textarea {...field("reason")} className="field-control" rows={2}
              value={draft.reason} onChange={(event) => change("reason", event.target.value)} />
            {fieldError("reason")}
          </div>

          {draft.mode !== "empty" && (
            <>
              <div className="form-columns">
                <div className="form-field">
                  <label htmlFor={field("recover_from_date").id}>Source date <span className="optional">Optional</span></label>
                  <input {...field("recover_from_date")} className="field-control" type="date"
                    min="0001-01-01" max="9999-12-31" value={draft.recover_from_date ?? ""}
                    onChange={(event) => change("recover_from_date", event.target.value || null)} />
                  {fieldError("recover_from_date")}
                </div>
                <div className="form-field">
                  <label htmlFor={field("replace_weekday").id}>Source weekday <span className="optional">Optional</span></label>
                  <select {...field("replace_weekday")} className="field-control" value={draft.replace_weekday ?? ""}
                    onChange={(event) => change("replace_weekday", (event.target.value || null) as OverrideInput["replace_weekday"])}>
                    <option value="">None</option>
                    {weekdays.map((weekday) => <option key={weekday} value={weekday}>{weekday[0].toUpperCase() + weekday.slice(1)}</option>)}
                  </select>
                </div>
              </div>

              <section className="period-editor" aria-labelledby={`${prefix}-periods`}>
                <div className="period-heading">
                  <h3 id={`${prefix}-periods`}>Periods</h3>
                  <Button type="button" variant="outline" disabled={periods.length >= maxPeriods} onClick={addPeriod}>
                    <Plus aria-hidden /> Add period
                  </Button>
                </div>
                {periods.length === 0 && <p className="field-help">No custom periods added.</p>}
                {periods.map((item, index) => (
                  <div className="period-row" key={item.key}>
                    <div className="form-field">
                      <label htmlFor={field(`periods.${index}.id`).id}>Number <span className="sr-only">for period {index + 1}</span></label>
                      <input {...field(`periods.${index}.id`)} type="number" min="1" max="65536"
                        className="field-control" value={Number.isNaN(item.id) ? "" : item.id + 1}
                        onChange={(event) => updatePeriod(item.key, "id", event.target.valueAsNumber - 1)} />
                      {fieldError(`periods.${index}.id`)}
                    </div>
                    <div className="form-field">
                      <label htmlFor={field(`periods.${index}.start_time`).id}>Starts <span className="sr-only">for period {index + 1}</span></label>
                      <input {...field(`periods.${index}.start_time`)} type="time" className="field-control"
                        value={item.start_time} onChange={(event) => updatePeriod(item.key, "start_time", event.target.value)} />
                      {fieldError(`periods.${index}.start_time`)}
                    </div>
                    <div className="form-field">
                      <label htmlFor={field(`periods.${index}.end_time`).id}>Ends <span className="sr-only">for period {index + 1}</span></label>
                      <input {...field(`periods.${index}.end_time`)} type="time" className="field-control"
                        value={item.end_time} onChange={(event) => updatePeriod(item.key, "end_time", event.target.value)} />
                      {fieldError(`periods.${index}.end_time`)}
                    </div>
                    <Button type="button" variant="ghost" size="icon" className="remove-period"
                      aria-label={`Remove period ${index + 1}`}
                      onClick={() => { onDirty(true); setPeriods((current) => current.filter(({ key }) => key !== item.key)); }}>
                      <Trash2 aria-hidden />
                    </Button>
                  </div>
                ))}
              </section>

              <div className="form-field">
                <label htmlFor={field("removals").id}>Remove periods <span className="optional">Optional</span></label>
                <input {...field("removals")} className="field-control" value={removals} placeholder="e.g. 2, 4"
                  onChange={(event) => { onDirty(true); setRemovals(event.target.value); }} />
                {fieldError("removals")}
              </div>
            </>
          )}

          <div className="form-columns editor-settings">
            <div className="form-field">
              <label htmlFor={field("source").id}>Recorded source</label>
              <select {...field("source")} className="field-control" value={draft.source}
                onChange={(event) => change("source", event.target.value as OverrideInput["source"])}>
                {sources.map((source) => <option key={source} value={source}>{sourceNames[source]}</option>)}
              </select>
            </div>
            <div className="form-field">
              <label htmlFor={field("is_active").id}>Status</label>
              <select {...field("is_active")} className="field-control" value={draft.is_active ? "active" : "inactive"}
                onChange={(event) => change("is_active", event.target.value === "active")}>
                <option value="active">Active</option>
                <option value="inactive">Inactive</option>
              </select>
            </div>
          </div>
          {Object.keys(errors).length > 0 && <p className="field-error" role="alert">Check the highlighted fields.</p>}
          {save.isError && <RequestError error={save.error} />}
        </fieldset>
      </div>
      <div className="editor-footer">
        <Button type="button" variant="outline" disabled={save.isPending} onClick={onCancel}>Cancel</Button>
        <Button type="submit" disabled={save.isPending}>
          {save.isPending ? "Saving…" : original ? "Save changes" : "Create override"}
        </Button>
      </div>
    </form>
  );
}
