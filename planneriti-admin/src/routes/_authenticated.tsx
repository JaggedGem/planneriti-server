import { createFileRoute, redirect } from "@tanstack/react-router";

import { AuthenticatedLayout } from "@/components/admin/authenticated-layout";
import { sessionQueryOptions } from "@/features/auth/queries";

export const Route = createFileRoute("/_authenticated")({
  beforeLoad: async ({ context }) => {
    const session = await context.queryClient.fetchQuery(sessionQueryOptions);
    if (!session) throw redirect({ to: "/login", replace: true });
    return { session };
  },
  component: AuthenticatedLayout,
});
