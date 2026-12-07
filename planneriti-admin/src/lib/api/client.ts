import { ApiError } from "./error";

const BASE_URL = (import.meta.env.VITE_API_BASE_URL || "/api/admin").replace(/\/+$/, "");

type HttpMethod = "GET" | "POST" | "PATCH" | "DELETE";

interface RequestOptions {
  method?: HttpMethod;
  body?: unknown;
  signal?: AbortSignal;
}

export async function apiRequest(
  path: string,
  { method = "GET", body, signal }: RequestOptions = {},
): Promise<unknown> {
  const response = await fetch(`${BASE_URL}${path}`, {
    method,
    credentials: "same-origin",
    cache: "no-store",
    signal,
    headers: {
      Accept: "application/json",
      ...(body === undefined ? {} : { "Content-Type": "application/json" }),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });

  if (response.status === 204) return undefined;

  const isJson = response.headers.get("content-type")?.includes("json");
  if (!response.ok) {
    const data: unknown = isJson ? await response.json().catch(() => undefined) : undefined;
    throw new ApiError(response.status, data);
  }

  if (!isJson) throw new Error("The server returned an unexpected response.");
  return response.json();
}
