import { expect, test } from "@playwright/test";

const username = process.env.PLAYWRIGHT_LIVE_USERNAME;
const password = process.env.PLAYWRIGHT_LIVE_PASSWORD;

test("persists overrides through the Rust API and its real session cookie", async ({ page, context }) => {
  test.skip(!username || !password, "Set live test credentials for a disposable Rust database.");
  const date = "2040-02-29";
  const reason = "Integration test schedule";
  const dateButton = page.getByRole("button", { name: "Feb 29, 2040", exact: true });

  await page.goto("/");
  await expect(page).toHaveURL(/\/login$/);
  await page.getByLabel("Username").fill(username!);
  await page.getByLabel("Password", { exact: true }).fill(password!);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("heading", { name: "Schedule overrides", exact: true })).toBeVisible();
  expect(await context.cookies()).toEqual(expect.arrayContaining([
    expect.objectContaining({ name: "__Host-admin_session", httpOnly: true, secure: true, path: "/" }),
  ]));

  await page.getByRole("button", { name: "New override", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Date", { exact: true }).fill(date);
  await dialog.getByLabel("Override type").selectOption("replace");
  await dialog.getByLabel("Reason").fill(reason);
  await dialog.getByLabel("Source date").fill("2040-02-28");
  await dialog.getByRole("button", { name: "Add period" }).click();
  await dialog.getByLabel("Starts for period 1").fill("08:20");
  await dialog.getByLabel("Ends for period 1").fill("09:40");
  await dialog.getByRole("button", { name: "Create override" }).click();
  await expect(dateButton).toBeVisible();

  await page.reload();
  await page.getByRole("searchbox").fill(reason);
  await page.getByRole("searchbox").press("Enter");
  await dateButton.click();
  await expect(dialog.getByLabel("Source date")).toHaveValue("2040-02-28");
  await expect(dialog.getByLabel("Starts for period 1")).toHaveValue("08:20");
  await dialog.getByLabel("Source date").fill("");
  await dialog.getByRole("button", { name: "Save changes" }).click();
  await expect(dialog).toHaveCount(0);
  await dateButton.click();
  await expect(dialog.getByLabel("Source date")).toHaveValue("");
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();

  const row = page.getByRole("row").filter({ has: dateButton });
  await row.getByRole("checkbox").click();
  await page.getByRole("button", { name: "Deactivate", exact: true }).click();
  await expect(row.getByText("Inactive", { exact: true })).toBeVisible();
  await row.getByRole("checkbox").click();
  await page.getByRole("button", { name: "Delete selected" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByRole("heading", { name: "No matching overrides" })).toBeVisible();

  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login$/);
  expect((await context.cookies()).find((cookie) => cookie.name === "__Host-admin_session")).toBeUndefined();
});
