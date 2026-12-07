import { maxBytes } from "@/lib/validation";
import { z } from "zod";

const MAX_USERNAME_BYTES = 64;
const MAX_PASSWORD_BYTES = 128;

export const loginRequestSchema = z.object({
  username: z
    .string()
    .trim()
    .min(1, "Username is required")
    .refine(maxBytes(MAX_USERNAME_BYTES), {
      message: `Username must not exceed ${MAX_USERNAME_BYTES} bytes`,
    }),

  password: z
    .string()
    .min(1, "Password is required")
    .refine(maxBytes(MAX_PASSWORD_BYTES), {
      message: `Password must not exceed ${MAX_PASSWORD_BYTES} bytes`,
    }),
});

export type LoginRequest = z.infer<typeof loginRequestSchema>;

export const loginResponseSchema = z.object({
  username: z.string(),
  authenticated: z.literal(true),
});

export const sessionSchema = z.object({
  username: z.string(),
  authenticated: z.literal(true),
  expires_at: z.iso.datetime(),
});

export type Session = z.infer<typeof sessionSchema>;
