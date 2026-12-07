import { endOfMonth, format, parseISO, startOfMonth } from "date-fns";

export function dateKey(date: Date) {
  return format(date, "yyyy-MM-dd");
}

export function displayDate(date: string, pattern = "EEE, MMM d, yyyy") {
  return format(parseISO(date), pattern);
}

export function monthBounds(month: Date) {
  return { start_date: dateKey(startOfMonth(month)), end_date: dateKey(endOfMonth(month)) };
}
