import { queryOptions } from "@tanstack/react-query";

import { apiRequest } from "@/lib/api/client";

import {
  bulkResultSchema, overrideListSchema, overrideSchema, type OverrideInput, type OverridePatch,
} from "./schema";

const resource = "/schedule/overrides";
export const overrideKeys = {
  all: ["overrides"] as const,
  lists: ["overrides", "list"] as const,
  detail: (id: number) => ["overrides", "detail", id] as const,
};

export interface ListFilters {
  page?: number;
  page_size?: number;
  start_date?: string;
  end_date?: string;
  search?: string;
  is_active?: boolean;
  field?: "date" | "updated_at" | "created_at" | "reason" | "is_active";
  direction?: "asc" | "desc";
}

export function overrideListOptions(filters: ListFilters) {
  return queryOptions({
    queryKey: [...overrideKeys.lists, filters],
    queryFn: async ({ signal }) => {
      const params = new URLSearchParams();
      for (const [key, value] of Object.entries(filters)) {
        if (value !== undefined && value !== "") params.set(key, String(value));
      }
      return overrideListSchema.parse(await apiRequest(`${resource}?${params}`, { signal }));
    },
  });
}

export function overrideDetailOptions(id: number) {
  return queryOptions({
    queryKey: overrideKeys.detail(id),
    queryFn: async ({ signal }) => overrideSchema.parse(await apiRequest(`${resource}/${id}`, { signal })),
    staleTime: 0,
  });
}

export async function createOverride(body: OverrideInput) {
  return overrideSchema.parse(await apiRequest(resource, { method: "POST", body }));
}

export async function updateOverride(id: number, body: OverridePatch) {
  return overrideSchema.parse(await apiRequest(`${resource}/${id}`, { method: "PATCH", body }));
}

export async function deleteOverride(id: number) {
  await apiRequest(`${resource}/${id}`, { method: "DELETE" });
}

export async function bulkDeleteOverrides(ids: number[]) {
  const body = { ids };
  return bulkResultSchema.parse(await apiRequest(`${resource}/bulk-delete`, { method: "POST", body }));
}

export async function bulkSetOverrideStatus(ids: number[], active: boolean) {
  const body = { overrides: ids.map((id) => ({ id, status: active })) };
  return bulkResultSchema.parse(await apiRequest(`${resource}/bulk-status`, { method: "POST", body }));
}
