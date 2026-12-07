import { LoginPage } from "@/features/auth/login-page";
import { createFileRoute, redirect } from "@tanstack/react-router";

import { sessionQueryOptions } from "@/features/auth/queries";

export const Route = createFileRoute("/login")({
  beforeLoad: async ({ context }) => {
    // An unavailable backend should leave the sign-in form usable.
    const session = await context.queryClient.fetchQuery(sessionQueryOptions).catch(() => null);
    if (session) throw redirect({ to: "/", replace: true });
  },
  component: LoginPage,
});
