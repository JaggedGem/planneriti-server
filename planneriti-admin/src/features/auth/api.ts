import { apiRequest } from "@/lib/api/client";
import { ApiError } from "@/lib/api/error";

import {
  loginResponseSchema,
  sessionSchema,
  type LoginRequest,
} from "./schemas";

export async function login(body: LoginRequest) {
  const response = await apiRequest("/login", {
    method: "POST",
    body,
  });

  return loginResponseSchema.parse(response);
}

export async function getSession(signal?: AbortSignal) {
  try {
    const response = await apiRequest("/session", {
      signal,
    });

    return sessionSchema.parse(response);
  } catch (error) {
    if (error instanceof ApiError && error.status === 401) {
      return null;
    }

    throw error;
  }
}

export async function logout() {
  await apiRequest("/logout", {
    method: "POST",
  });
}
