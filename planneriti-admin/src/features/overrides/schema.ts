import { z } from "zod";

import { maxBytes } from "@/lib/validation";

export const modes = ["modify", "replace", "empty"] as const;
export const sources = ["manual", "ocr", "import"] as const;
export const weekdays = ["monday", "tuesday", "wednesday", "thursday", "friday"] as const;

export const modeNames = {
  modify: "Modify schedule",
  replace: "Replace schedule",
  empty: "Cancel classes",
} as const;

export const sourceNames = { manual: "Manual", ocr: "OCR", import: "Import" } as const;

export const scheduleDate = z.iso.date().refine((value) => !value.startsWith("0000"), {
  message: "Enter a date with a year between 1 and 9999.",
});

export const periodId = z.number().int().min(0).max(65_535);
const id = z.number().int().positive();
const time = z.string().regex(/^(?:[01]\d|2[0-3]):[0-5]\d$/, "Enter a time in hours and minutes.");
const period = z.object({ id: periodId, start_time: time, end_time: time });

export const maxPeriods = 256;
export const maxReasonBytes = 4096;
export const maxSearchBytes = 256;

const overrideFields = z.object({
  mode: z.enum(modes),
  reason: z.string(),
  replace_weekday: z.enum(weekdays).nullable(),
  recover_from_date: scheduleDate.nullable(),
  is_active: z.boolean(),
  source: z.enum(sources),
  periods: z.array(period),
  removals: z.array(periodId),
});

export const overrideSchema = overrideFields.extend({
  id,
  date: scheduleDate,
  replace_weekday: overrideFields.shape.replace_weekday.default(null),
  recover_from_date: overrideFields.shape.recover_from_date.default(null),
});

export const overrideListSchema = z.object({
  items: z.array(overrideSchema),
  total: z.number().int().nonnegative(),
  page: z.number().int().positive(),
  page_size: z.number().int().positive(),
});

export const bulkResultSchema = z.object({
  requested: z.number().int().nonnegative(),
  affected: z.number().int().nonnegative(),
  unchanged: z.number().int().nonnegative().optional(),
  not_found_ids: z.array(id),
});

export const overrideInputSchema = overrideFields.extend({
  date: scheduleDate,
  reason: z.string().refine(maxBytes(maxReasonBytes), "Use at most 4,096 bytes.")
    .refine((value) => !value.includes("\0"), "Remove null characters."),
  periods: z.array(period).max(maxPeriods),
  removals: z.array(periodId).max(maxPeriods),
}).superRefine(({ date, recover_from_date, periods, removals }, context) => {
  if (date === recover_from_date) {
    context.addIssue({ code: "custom", path: ["recover_from_date"], message: "Choose a different source date." });
  }
  const ids = new Set<number>();
  periods.forEach((item, index) => {
    if (ids.has(item.id)) {
      context.addIssue({ code: "custom", path: ["periods", index, "id"], message: "Period numbers must be unique." });
    }
    ids.add(item.id);
    if (item.start_time >= item.end_time) {
      context.addIssue({ code: "custom", path: ["periods", index, "end_time"], message: "End time must be after start time." });
    }
  });
  if (new Set(removals).size !== removals.length) {
    context.addIssue({ code: "custom", path: ["removals"], message: "Removed period numbers must be unique." });
  }
});

export type Override = z.infer<typeof overrideSchema>;
export type OverrideInput = z.infer<typeof overrideInputSchema>;
export type OverridePatch = Partial<Omit<OverrideInput, "date">>;
export type OverridePeriod = OverrideInput["periods"][number];

export function overridePatch(original: Override, input: OverrideInput): OverridePatch {
  const { date: _date, ...fields } = input;
  return Object.fromEntries(
    Object.entries(fields).filter(([key, value]) => (
      JSON.stringify(value) !== JSON.stringify(original[key as keyof typeof fields])
    )),
  );
}
