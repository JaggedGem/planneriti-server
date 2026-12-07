import { createWorker, OEM, PSM } from "tesseract.js";
import workerUrl from "tesseract.js/dist/worker.min.js?url";
import coreUrl from "tesseract.js-core/tesseract-core-lstm.wasm.js?url";
import romanianUrl from "@tesseract.js-data/ron/4.0.0_best_int/ron.traineddata.gz?url";

import { parseScheduleText } from "./parse";

const maxFileSize = 12 * 1024 * 1024;

async function prepareImage(file: File): Promise<HTMLCanvasElement> {
  if (!file.size || file.size > maxFileSize) {
    throw new Error("Choose a schedule image under 12 MB.");
  }

  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file);
  } catch {
    throw new Error("The image could not be opened. Try a PNG, JPEG, or WebP file.");
  }

  try {
    const scale = Math.min(3.5, 1_200 / bitmap.width, 1_400 / bitmap.height);
    const width = Math.max(1, Math.round(bitmap.width * scale));
    const height = Math.max(1, Math.round(bitmap.height * scale));
    const padding = 12;
    const canvas = document.createElement("canvas");
    canvas.width = width + 2 * padding;
    canvas.height = height + 2 * padding;

    const context = canvas.getContext("2d");
    if (!context) throw new Error("Image processing is unavailable in this browser.");
    context.fillStyle = "white";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, padding, padding, width, height);
    return canvas;
  } finally {
    bitmap.close();
  }
}

function findRedDate(canvas: HTMLCanvasElement): HTMLCanvasElement | null {
  const context = canvas.getContext("2d");
  if (!context) return null;

  // The CEITI header prints the date in red below the logo.
  const bandTop = Math.floor(canvas.height * 0.31);
  const bandHeight = Math.ceil(canvas.height * 0.23);
  const band = context.getImageData(0, bandTop, canvas.width, bandHeight);
  const isRed = (offset: number) => {
    const { data } = band;
    return data[offset] >= 85 && data[offset] - Math.max(data[offset + 1], data[offset + 2]) >= 40;
  };
  let left = band.width;
  let right = -1;
  let top = band.height;
  let bottom = -1;

  for (let y = 0; y < band.height; y++) {
    for (let x = 0; x < band.width; x++) {
      if (!isRed((y * band.width + x) * 4)) continue;
      left = Math.min(left, x);
      right = Math.max(right, x);
      top = Math.min(top, y);
      bottom = Math.max(bottom, y);
    }
  }

  const width = right - left + 1;
  const height = bottom - top + 1;
  if (width < canvas.width * 0.18 || height > canvas.height * 0.1) return null;
  const date = document.createElement("canvas");
  const padding = 12;
  date.width = width + padding * 2;
  date.height = height + padding * 2;
  const output = date.getContext("2d");
  if (!output) return null;
  output.fillStyle = "white";
  output.fillRect(0, 0, date.width, date.height);

  const text = output.createImageData(width, height);
  text.data.fill(255);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if (!isRed(((top + y) * band.width + left + x) * 4)) continue;
      const offset = (y * width + x) * 4;
      text.data.fill(0, offset, offset + 3);
    }
  }
  output.putImageData(text, padding, padding);
  return date;
}

export async function recognizeSchedule(file: File, cancel: AbortSignal, onProgress: (percent: number) => void) {
  const timeout = AbortSignal.timeout(45_000);
  const signal = AbortSignal.any([cancel, timeout]);
  const canvas = await prepareImage(file);
  const dateImage = findRedDate(canvas);
  signal.throwIfAborted();

  let worker: Awaited<ReturnType<typeof createWorker>> | undefined;
  let finished = false;
  let fail: (error: unknown) => void = () => {};
  const interrupted = new Promise<never>((_, reject) => { fail = reject; });
  const interrupt = () => fail(signal.reason);
  signal.addEventListener("abort", interrupt, { once: true });

  async function recognize() {
    const modelDirectory = new URL(".", new URL(romanianUrl, window.location.href));
    let readingDate = false;
    const activeWorker = await createWorker("ron", OEM.LSTM_ONLY, {
      workerPath: workerUrl,
      workerBlobURL: false,
      corePath: coreUrl,
      langPath: modelDirectory.href,
      cacheMethod: "none",
      logger: (message) => {
        if (finished || message.status !== "recognizing text") return;
        const percent = readingDate ? 90 + message.progress * 10 : message.progress * (dateImage ? 90 : 100);
        onProgress(Math.round(percent));
      },
      errorHandler: fail,
    });

    if (finished) {
      await activeWorker.terminate();
      throw new DOMException("Image recognition ended.", "AbortError");
    }

    worker = activeWorker;
    await worker.setParameters({ tessedit_pageseg_mode: PSM.SINGLE_BLOCK });
    const { data } = await worker.recognize(canvas);
    const scan = parseScheduleText(data.text);
    if (!dateImage) return scan;

    readingDate = true;
    await worker.setParameters({ tessedit_pageseg_mode: PSM.SINGLE_LINE });
    const dateText = await worker.recognize(dateImage);
    return { ...scan, date: parseScheduleText(dateText.data.text).date ?? scan.date };
  }

  try {
    return await Promise.race([recognize(), interrupted]);
  } catch {
    if (cancel.aborted) throw cancel.reason;
    throw new Error(timeout.aborted
      ? "The scan took too long. Try a smaller or clearer image."
      : "Could not read the schedule image. Try again or enter the schedule manually.");
  } finally {
    finished = true;
    signal.removeEventListener("abort", interrupt);
    await worker?.terminate();
  }
}
