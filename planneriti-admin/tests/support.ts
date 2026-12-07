import type { Page } from "@playwright/test";

export interface FixtureOverride {
  id: number;
  date: string;
  mode: "modify" | "replace" | "empty";
  reason: string;
  is_active: boolean;
  source: "manual" | "ocr" | "import";
  periods: { id: number; start_time: string; end_time: string }[];
  removals: number[];
  recover_from_date?: string | null;
  replace_weekday?: string | null;
}

export interface MockAdmin {
  signedIn: boolean;
  listUnavailable: boolean;
  items: FixtureOverride[];
  writes: { path: string; method: string; body: unknown }[];
}

export async function mockAdmin(
  page: Page,
  { signedIn = false, items = [] }: { signedIn?: boolean; items?: FixtureOverride[] } = {},
): Promise<MockAdmin> {
  const state: MockAdmin = { signedIn, listUnavailable: false, items: structuredClone(items), writes: [] };
  let nextId = Math.max(0, ...items.map((item) => item.id)) + 1;

  await page.route("**/api/admin/**", async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    const path = url.pathname.replace("/api/admin", "");
    const method = request.method();
    const body = request.postDataJSON();
    const send = (status: number, json?: unknown) => route.fulfill({ status, json });
    const deny = () => send(401, { message: "Administrator authentication required" });

    if (method !== "GET") state.writes.push({ path, method, body });
    if (path === "/login" && method === "POST") {
      if (body.username !== "admin" || body.password !== "correct-password") return deny();
      state.signedIn = true;
      return send(200, { username: "admin", authenticated: true });
    }
    if (!state.signedIn) return deny();
    if (path === "/session") return send(200, { username: "admin", authenticated: true, expires_at: "2035-01-01T00:00:00Z" });
    if (path === "/logout") {
      state.signedIn = false;
      return send(204);
    }

    if (path === "/schedule/overrides" && method === "GET") {
      if (state.listUnavailable) return send(503, { message: "Server busy" });
      const first = url.searchParams.get("start_date");
      const last = url.searchParams.get("end_date");
      const search = url.searchParams.get("search")?.toLowerCase();
      const active = url.searchParams.get("is_active");
      const pageSize = Number(url.searchParams.get("page_size")) || 20;
      const page = Number(url.searchParams.get("page")) || 1;
      const direction = url.searchParams.get("direction") === "asc" ? 1 : -1;
      const filtered = state.items.filter((item) => (
        (!first || item.date >= first) && (!last || item.date <= last)
        && (!search || item.reason.toLowerCase().includes(search))
        && (active === null || String(item.is_active) === active)
      )).sort((a, b) => direction * a.date.localeCompare(b.date));
      const offset = (page - 1) * pageSize;
      return send(200, { items: filtered.slice(offset, offset + pageSize), page, page_size: pageSize, total: filtered.length });
    }
    if (path === "/schedule/overrides" && method === "POST") {
      const item = { ...body, id: nextId++ };
      state.items.push(item);
      return send(201, item);
    }
    if (path.endsWith("/bulk-status")) {
      const result = { requested: body.overrides.length, affected: 0, unchanged: 0, not_found_ids: [] as number[] };
      for (const { id, status } of body.overrides) {
        const item = state.items.find((candidate) => candidate.id === id);
        if (!item) result.not_found_ids.push(id);
        else if (item.is_active === status) result.unchanged++;
        else { item.is_active = status; result.affected++; }
      }
      return send(200, result);
    }
    if (path.endsWith("/bulk-delete")) {
      const notFound = body.ids.filter((id: number) => !state.items.some((item) => item.id === id));
      state.items = state.items.filter((item) => !body.ids.includes(item.id));
      return send(200, { requested: body.ids.length, affected: body.ids.length - notFound.length, not_found_ids: notFound });
    }

    const match = path.match(/^\/schedule\/overrides\/(\d+)$/);
    const item = state.items.find((candidate) => candidate.id === Number(match?.[1]));
    if (!item) return send(404, { message: "The requested override was not found" });
    switch (method) {
      case "GET": return send(200, item);
      case "PATCH": Object.assign(item, body); return send(200, item);
      case "DELETE": state.items = state.items.filter(({ id }) => id !== item.id); return send(204);
      default: return send(405);
    }
  });

  return state;
}
