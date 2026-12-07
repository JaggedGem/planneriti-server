import { expect, test, type Page } from "@playwright/test";

import { mockAdmin } from "./support";

const date = "2026-11-17";
const times = [
  ["08:00", "08:50"],
  ["09:00", "09:50"],
  ["10:00", "10:50"],
  ["11:00", "11:50"],
  ["12:00", "12:50"],
];

async function scheduleImage(page: Page) {
  const base64 = await page.evaluate(({ periods }) => {
    const canvas = document.createElement("canvas");
    canvas.width = 299;
    canvas.height = 210;
    const context = canvas.getContext("2d")!;
    context.fillStyle = "white";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.fillStyle = "#1a2836";
    context.fillRect(129, 4, 21, 18);
    context.fillStyle = "#d71934";
    context.fillRect(152, 5, 22, 3);
    context.fillRect(152, 11, 22, 3);
    context.fillRect(152, 17, 22, 3);

    context.textAlign = "center";
    context.font = "bold 23px serif";
    context.fillStyle = "#192c3a";
    context.fillText("CEITI", 151, 45);
    context.font = "bold 20px serif";
    context.fillStyle = "#0066b7";
    context.fillText("O R A R U L", 151, 66);

    context.textAlign = "left";
    context.font = "bold 14px Arial";
    const heading = "sunetelor pentru miercuri, ";
    const headerDate = "17 noiembrie 2026";
    const dateWidth = context.measureText(headerDate).width;
    const dateStart = 292 - dateWidth;
    context.fillText(heading, 5, 86, dateStart - 6);
    context.fillStyle = "#cb0000";
    context.fillText(headerDate, dateStart, 86);
    context.font = "bold 17px Arial";
    context.fillStyle = "black";
    const ordinals = ["I", "II", "III", "IV", "V"];
    periods.forEach(([start, end], index) => {
      const row = `${ordinals[index]} per.  ${start.replace(/^0/, "")} - ${end.replace(/^0/, "")}`;
      context.fillText(row, 48, 106 + index * 21);
    });

    return canvas.toDataURL("image/png").split(",")[1];
  }, { periods: times });
  return { name: "orar-ceiti.png", mimeType: "image/png", buffer: Buffer.from(base64, "base64") };
}

test("defaults to dark even with a light browser preference", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "light" });
  await mockAdmin(page, { signedIn: true });
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Schedule overrides", exact: true })).toBeVisible();
  await expect(page.locator("html")).toHaveCSS("color-scheme", "dark");
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(17, 19, 29)");
  await expect(page.getByRole("region", { name: "Overrides", exact: true })).toHaveCSS("background-color", "rgb(27, 30, 43)");
  await page.getByRole("button", { name: "New override" }).click();
  await expect(page.getByRole("dialog")).toHaveCSS("background-color", "rgb(32, 35, 50)");
});

test("scans a CEITI-style image locally and fills editable date and periods", async ({ page }) => {
  test.setTimeout(60_000);
  const backend = await mockAdmin(page, { signedIn: true });
  await page.route("http://localhost:4174/", async (route) => {
    const response = await route.fetch();
    await route.fulfill({
      response,
      headers: {
        ...response.headers(),
        "content-security-policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data:",
      },
    });
  });

  const requests: string[] = [];
  page.on("request", (request) => requests.push(request.url()));
  await page.goto("/");
  await page.getByRole("button", { name: "New override", exact: true }).click();
  const dialog = page.getByRole("dialog");
  expect(requests.some((url) => url.includes("traineddata"))).toBe(false);

  await dialog.getByLabel("Schedule image", { exact: true }).setInputFiles(await scheduleImage(page));
  const preview = dialog.getByRole("list", { name: "Detected periods" });
  await expect(preview.or(dialog.getByRole("alert"))).toBeVisible({ timeout: 25_000 });
  await expect(preview.getByRole("listitem")).toHaveCount(5);
  for (const [start, end] of times) await expect(preview).toContainText(`${start}–${end}`);
  expect(backend.writes).toHaveLength(0);
  expect(requests.some((url) => url.includes("ron.traineddata"))).toBe(true);
  expect(requests.every((url) => new URL(url).host === "localhost:4174")).toBe(true);

  await dialog.getByRole("button", { name: "Fill schedule" }).click();
  await expect(dialog.getByLabel("Date", { exact: true })).toHaveValue(date);
  await expect(dialog.getByLabel("Override type")).toHaveValue("replace");
  await expect(dialog.getByLabel("Recorded source")).toHaveValue("ocr");
  await expect(dialog.getByLabel("Number for period 1")).toHaveValue("1");
  await dialog.getByLabel("Ends for period 5").fill("12:55");
  expect(backend.writes).toHaveLength(0);

  await dialog.getByRole("button", { name: "Create override" }).click();
  await expect(page.getByRole("button", { name: "Nov 17, 2026", exact: true })).toBeVisible();
  expect(backend.writes.at(-1)?.body).toMatchObject({
    date,
    mode: "replace",
    source: "ocr",
    periods: times.map(([start_time, end_time], id) => ({ id, start_time, end_time: id === 4 ? "12:55" : end_time })),
  });
});

test("keeps the draft unchanged when an image cannot be opened", async ({ page }) => {
  const backend = await mockAdmin(page, { signedIn: true });
  await page.goto("/");
  await page.getByRole("button", { name: "New override", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Date", { exact: true }).fill("2026-11-19");
  await dialog.getByLabel("Schedule image", { exact: true }).setInputFiles({
    name: "invalid.png", mimeType: "image/png", buffer: Buffer.from("invalid png"),
  });
  await expect(dialog.getByRole("alert")).toContainText("The image could not be opened");
  await expect(dialog.getByLabel("Date", { exact: true })).toHaveValue("2026-11-19");
  await expect(dialog.getByRole("button", { name: "Fill schedule" })).toHaveCount(0);
  expect(backend.writes).toHaveLength(0);
});
