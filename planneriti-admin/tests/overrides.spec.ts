import { expect, test } from "@playwright/test";

import { mockAdmin, type FixtureOverride } from "./support";

const fixtures: FixtureOverride[] = Array.from({ length: 12 }, (_, index) => ({
  id: index + 1,
  date: `2026-12-${String(index + 1).padStart(2, "0")}`,
  mode: index === 0 ? "replace" : "modify",
  reason: index === 0 ? "Exam preparation" : `Class change ${index + 1}`,
  is_active: index % 2 === 0,
  source: "manual",
  periods: index === 0 ? [{ id: 2, start_time: "08:15", end_time: "09:45" }] : [],
  removals: [],
  recover_from_date: index === 0 ? "2026-11-30" : undefined,
}));

test("protects the dashboard, validates sign-in, restores a session, and signs out", async ({ page }) => {
  const backend = await mockAdmin(page);
  await page.goto("/");
  await expect(page).toHaveURL(/\/login$/);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByText("Username is required")).toBeVisible();
  await expect(page.getByText("Password is required")).toBeVisible();
  expect(backend.writes).toHaveLength(0);

  await signIn(page, "wrong-password");
  await expect(page.getByRole("alert")).toContainText("incorrect");
  await page.getByRole("button", { name: "Show password" }).click();
  await expect(page.getByLabel("Password", { exact: true })).toHaveAttribute("type", "text");
  await signIn(page);
  await expect(page.getByRole("heading", { name: "Schedule overrides", exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "No overrides yet" })).toBeVisible();

  await page.reload();
  await expect(page.getByRole("heading", { name: "Schedule overrides", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login$/);
  await page.goto("/");
  await expect(page).toHaveURL(/\/login$/);
});

test("searches, sorts, paginates and filters with calendar and date range controls", async ({ page }) => {
  await page.clock.setFixedTime(new Date("2026-12-08T12:00:00Z"));
  await mockAdmin(page, { signedIn: true, items: fixtures });
  await page.goto("/");
  await expect(page.getByText("12 results")).toBeVisible();
  await expect(page.getByText("1–10 of 12")).toBeVisible();
  await page.getByRole("button", { name: "Next page" }).click();
  await expect(page.getByText("11–12 of 12")).toBeVisible();
  await expect(page.getByText("Exam preparation", { exact: true }).first()).toBeVisible();

  await page.getByRole("button", { name: "Date", exact: true }).click();
  await expect(page.getByRole("columnheader", { name: "Date" })).toHaveAttribute("aria-sort", "ascending");
  await expect(page.getByText("1–10 of 12")).toBeVisible();

  await page.getByRole("searchbox").fill("Exam");
  await page.getByRole("searchbox").press("Enter");
  await expect(page.getByText("1 result", { exact: true })).toBeVisible();
  await page.getByLabel("Filter by status").selectOption("false");
  await expect(page.getByRole("heading", { name: "No matching overrides" })).toBeVisible();
  await page.getByRole("button", { name: "Clear filters" }).first().click();

  await page.getByRole("button", { name: "Date range" }).click();
  await page.getByLabel("From", { exact: true }).fill("2026-12-10");
  await page.getByLabel("To", { exact: true }).fill("2026-12-05");
  await page.getByRole("button", { name: "Apply dates" }).click();
  await expect(page.getByRole("alert")).toContainText("end date");
  await page.getByLabel("To", { exact: true }).fill("2026-12-12");
  await page.getByRole("button", { name: "Apply dates" }).click();
  await expect(page.getByText("3 results")).toBeVisible();
  await page.getByRole("button", { name: "Tuesday, December 1, 2026, active override" }).click();
  await expect(page.getByText("1 result", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Clear selected date" }).click();
  await expect(page.getByText("12 results")).toBeVisible();
});

test("validates periods and persists create, patch, and single delete", async ({ page }) => {
  const backend = await mockAdmin(page, { signedIn: true });
  await page.goto("/");
  await page.getByRole("button", { name: "New override", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Date", { exact: true }).fill("2026-12-19");
  await dialog.getByLabel("Reason").fill("Exam preparation");
  await dialog.getByLabel("Source date").fill("2026-12-19");
  await dialog.getByRole("button", { name: "Add period" }).click();
  await dialog.getByLabel("Starts for period 1").fill("10:00");
  await dialog.getByLabel("Ends for period 1").fill("09:00");
  await dialog.getByLabel("Remove periods").fill("2, 2");
  await dialog.getByRole("button", { name: "Create override" }).click();
  await expect(dialog.getByText("Choose a different source date.")).toBeVisible();
  await expect(dialog.getByText("End time must be after start time.")).toBeVisible();
  await expect(dialog.getByText("Removed period numbers must be unique.")).toBeVisible();
  expect(backend.writes).toHaveLength(0);

  await dialog.getByLabel("Source date").fill("2026-12-18");
  await dialog.getByLabel("Ends for period 1").fill("11:10");
  await dialog.getByLabel("Remove periods").fill("2, 3");
  await dialog.getByRole("button", { name: "Create override" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Dec 19, 2026", exact: true })).toBeVisible();
  expect(backend.writes.at(-1)?.body).toMatchObject({
    date: "2026-12-19",
    recover_from_date: "2026-12-18",
    periods: [{ id: 0, start_time: "10:00", end_time: "11:10" }],
    removals: [1, 2],
  });

  await page.getByRole("button", { name: "Dec 19, 2026", exact: true }).click();
  await expect(dialog.getByLabel("Date", { exact: true })).toHaveAttribute("readonly", "");
  await expect(dialog.getByLabel("Ends for period 1")).toHaveValue("11:10");
  await dialog.getByLabel("Source date").fill("");
  await dialog.getByLabel("Reason").fill("Revised exam");
  await dialog.getByRole("button", { name: "Save changes" }).click();
  await expect(dialog).toHaveCount(0);
  expect(backend.writes.at(-1)?.body).toEqual({ reason: "Revised exam", recover_from_date: null });

  await page.getByRole("button", { name: /Actions for/ }).click();
  await page.getByRole("menuitem", { name: "Delete override" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Cancel" }).click();
  expect(backend.items).toHaveLength(1);
  await page.getByRole("button", { name: /Actions for/ }).click();
  await page.getByRole("menuitem", { name: "Delete override" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByRole("heading", { name: "No matching overrides" })).toBeVisible();
  expect(backend.items).toHaveLength(0);
});

test("loads the latest saved override before reopening the editor", async ({ page }) => {
  const backend = await mockAdmin(page, { signedIn: true, items: fixtures.slice(0, 1) });
  await page.goto("/");
  const date = page.getByRole("button", { name: "Dec 1, 2026", exact: true });
  const dialog = page.getByRole("dialog");
  await date.click();
  await expect(dialog.getByLabel("Reason")).toHaveValue("Exam preparation");
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();

  backend.items[0].reason = "Changed by another administrator";
  const detail = Promise.withResolvers<void>();
  await page.route("**/api/admin/schedule/overrides/1", async (route) => {
    if (route.request().method() === "GET") await detail.promise;
    await route.fallback();
  });
  await date.click();
  await expect(dialog.getByRole("status")).toHaveText("Loading override…");
  detail.resolve();
  await expect(dialog.getByLabel("Reason")).toHaveValue("Changed by another administrator");
  await dialog.getByLabel("Status", { exact: true }).selectOption("inactive");
  await dialog.getByRole("button", { name: "Save changes" }).click();
  await expect(dialog).toHaveCount(0);
  expect(backend.writes.at(-1)?.body).toEqual({ is_active: false });
});

test("changes and deletes multiple overrides through the bulk endpoints", async ({ page }) => {
  const backend = await mockAdmin(page, { signedIn: true, items: fixtures.slice(0, 2) });
  await page.goto("/");
  const selectAll = page.getByRole("checkbox", { name: "Select all overrides on this page" });
  await selectAll.click();
  await expect(page.getByText("2 selected")).toBeVisible();
  await page.getByRole("button", { name: "Activate", exact: true }).click();
  await expect(page.getByText("1 override activated.")).toBeVisible();
  expect(backend.writes.at(-1)).toMatchObject({
    path: "/schedule/overrides/bulk-status",
    body: { overrides: [{ id: 2, status: true }, { id: 1, status: true }] },
  });

  await selectAll.click();
  await page.getByRole("button", { name: "Delete selected" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByRole("heading", { name: "No overrides yet" })).toBeVisible();
  expect(backend.writes.at(-1)).toMatchObject({ path: "/schedule/overrides/bulk-delete", body: { ids: [2, 1] } });
});

test("retries an unavailable list and returns to sign-in when a write gets a 401", async ({ page }) => {
  const backend = await mockAdmin(page, { signedIn: true, items: fixtures.slice(0, 1) });
  backend.listUnavailable = true;
  await page.goto("/");
  const panel = page.getByRole("region", { name: "Overrides", exact: true });
  await expect(panel.getByRole("alert")).toContainText("server is unavailable");
  backend.listUnavailable = false;
  await panel.getByRole("button", { name: "Try again" }).click();
  await expect(panel.getByRole("button", { name: "Dec 1, 2026", exact: true })).toBeVisible();
  backend.signedIn = false;
  await page.getByRole("button", { name: /Actions for/ }).click();
  await page.getByRole("menuitem", { name: "Deactivate" }).click();
  await expect(page).toHaveURL(/\/login$/);
  await expect(page.getByText("Exam preparation")).toHaveCount(0);
});

test("fits the dashboard and editor on a narrow viewport", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 740 });
  await mockAdmin(page, { signedIn: true, items: fixtures.slice(0, 1) });
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Calendar" })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(360);
  await page.getByRole("button", { name: "New override", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Add period" }).click();
  await expect(dialog.getByRole("button", { name: "Create override" })).toBeInViewport();
  expect(await dialog.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
});

async function signIn(page: Parameters<typeof mockAdmin>[0], password: string = "correct-password") {
  await page.getByLabel("Username").fill("admin");
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByRole("button", { name: "Sign in" }).click();
}
