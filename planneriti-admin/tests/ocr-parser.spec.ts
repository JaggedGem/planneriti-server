import { expect, test } from "@playwright/test";

import { parseScheduleText } from "../src/features/overrides/ocr/parse";

test("parses the date and Roman-numbered periods from the supplied example text", () => {
  const result = parseScheduleText(`
    CEITI
    O R A R U L
    sunetelor pentru miercuri, 17 noiembrie 2026
    I per. 8:00 - 8:50
    II per. 9:00 – 9:50
    III per. 10:00- 10:50
    IV per. 11:00- 11:50
    V per. 12:00- 12:50
  `);

  expect(result).toEqual({
    date: "2026-11-17",
    periods: [
      { id: 0, start_time: "08:00", end_time: "08:50" },
      { id: 1, start_time: "09:00", end_time: "09:50" },
      { id: 2, start_time: "10:00", end_time: "10:50" },
      { id: 3, start_time: "11:00", end_time: "11:50" },
      { id: 4, start_time: "12:00", end_time: "12:50" },
    ],
    unreadableRows: 0,
  });
});

test("keeps confident numbered rows and omits ambiguous or invalid rows", () => {
  const result = parseScheduleText(`
    31.11.2026
    | per. 8.OO — 8.5O
    II per. 10:00 - 09:20
    III per. 10:00 - 10:50
    III per. 10:10 - 10:50
    IV per. 11:00 - I1:50
    V per. 12:00 - 35:59
  `);

  expect(result).toEqual({
    date: null,
    periods: [
      { id: 0, start_time: "08:00", end_time: "08:50" },
      { id: 3, start_time: "11:00", end_time: "11:50" },
    ],
    unreadableRows: 3,
  });
});

test("uses later period numbers to resolve the indistinct first three Roman labels", () => {
  const result = parseScheduleText(`
    17 noiembrie 2026
    l per. 8:00 - 8:50
    Il per. 9:00 - 9:50
    Il per. 10:00 - 10:50
    IV per. 11:00 - 11:50
    V per. 12:00 - 12:50
  `);

  expect(result.unreadableRows).toBe(0);
  expect(result.periods.map(({ id }) => id)).toEqual([0, 1, 2, 3, 4]);
});
