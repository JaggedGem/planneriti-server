import { createFileRoute } from "@tanstack/react-router";

import { OverridesPage } from "@/features/overrides/overrides-page";

export const Route = createFileRoute("/_authenticated/")({
  component: OverridesPage,
});
