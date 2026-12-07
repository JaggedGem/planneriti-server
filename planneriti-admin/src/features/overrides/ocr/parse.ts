import { scheduleDate, type OverridePeriod } from "../schema";

const months = [
  "ianuarie", "februarie", "martie", "aprilie", "mai", "iunie",
  "iulie", "august", "septembrie", "octombrie", "noiembrie", "decembrie",
];
const periodOrdinals = [
  "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X",
  "XI", "XII", "XIII", "XIV", "XV", "XVI", "XVII", "XVIII", "XIX", "XX",
];

const textDate = new RegExp(String.raw`\b(\d{1,2})\s+(${months.join("|")})\s+(\d{4})\b`, "iu");
const numericDate = /\b(\d{1,2})[./-](\d{1,2})[./-](\d{4})\b/u;
const time = String.raw`([\doil|]{1,2})\s*[:.;]?\s*([\doil|]{2})`;
const timeRange = new RegExp(String.raw`^(.*?)\s*${time}(?:\s*[-–—−:]\s*|\s+)${time}(?![\w:])`, "iu");
const periodLabel = /^([ivxl|!1\d]+)\s*[.)]?\s*(?:(?:per|ora)\s*[.:]?)?$/iu;

export interface ScheduleScan {
  date: string | null;
  periods: OverridePeriod[];
  unreadableRows: number;
}

function parseDate(text: string): string | null {
  const localized = textDate.exec(text);
  const numeric = localized ? null : numericDate.exec(text);
  const match = localized ?? numeric;
  if (!match) return null;

  const month = localized ? months.indexOf(localized[2].toLowerCase()) + 1 : Number(match[2]);
  const date = `${match[3]}-${String(month).padStart(2, "0")}-${match[1].padStart(2, "0")}`;
  return scheduleDate.safeParse(date).success ? date : null;
}

function parseOrdinal(label: string): number {
  if (/^\d+$/u.test(label)) return Number(label);
  return periodOrdinals.indexOf(label.replace(/[|!1l]/gu, "I").toUpperCase()) + 1;
}

function parseClock(hours: string, minutes: string): string | null {
  const digits = (value: string) => Number(value.replace(/o/giu, "0").replace(/[il|]/giu, "1"));
  const hour = digits(hours);
  const minute = digits(minutes);
  if (hour > 23 || minute > 59) return null;
  return `${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;
}

interface ScannedRow {
  label: string;
  number: number;
  start: string;
  end: string;
}

function resolveRomanStrokes(rows: ScannedRow[]): boolean {
  // In these schedules the first three Roman numerals are printed as narrow strokes.
  // Recover their row numbers only if later labels and the time order confirm the sequence.
  return rows.length >= 4 && rows.every((row, index) => (
    (row.number === index + 1 || index < 3 && /^[iIl|!1]*$/u.test(row.label))
    && (index === 0 || row.start >= rows[index - 1].end)
  ));
}

export function parseScheduleText(raw: string): ScheduleScan {
  const text = raw.normalize("NFKD").replace(/\p{M}/gu, "");
  const rows: ScannedRow[] = [];
  let unreadableRows = 0;

  for (const line of text.split(/\r?\n/u)) {
    const range = timeRange.exec(line.trim());
    const prefix = range?.[1].trim() ?? "";
    const label = periodLabel.exec(prefix)?.[1];
    const hasPeriodMarker = /\b(?:per|ora)\b/iu.test(line);
    if (!range || !label && !/^(?:per|ora)[.:]?$/iu.test(prefix)) {
      if (hasPeriodMarker || range && /[:.]/u.test(range[0])) unreadableRows++;
      continue;
    }

    const number = label ? parseOrdinal(label) : 0;
    const start = parseClock(range[2], range[3]);
    const end = parseClock(range[4], range[5]);
    if (number > 65_536 || !start || !end || start >= end) {
      unreadableRows++;
      continue;
    }
    rows.push({ label: label ?? "", number, start, end });
  }

  const sequential = unreadableRows === 0 && resolveRomanStrokes(rows);
  const periods = new Map<number, OverridePeriod>();
  const ambiguous = new Set<number>();
  for (const [index, row] of rows.entries()) {
    const id = sequential ? index : row.number - 1;
    if (id < 0) {
      unreadableRows++;
      continue;
    }
    if (ambiguous.has(id)) continue;
    const previous = periods.get(id);
    if (previous && (previous.start_time !== row.start || previous.end_time !== row.end)) {
      ambiguous.add(id);
      periods.delete(id);
      unreadableRows++;
    } else {
      periods.set(id, { id, start_time: row.start, end_time: row.end });
    }
  }

  return {
    date: parseDate(text),
    periods: [...periods.values()].sort((a, b) => a.id - b.id),
    unreadableRows,
  };
}
