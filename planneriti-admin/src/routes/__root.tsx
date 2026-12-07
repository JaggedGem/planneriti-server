import type { QueryClient } from "@tanstack/react-query";
import { createRootRouteWithContext, Outlet } from "@tanstack/react-router";

import { RouteError, RouteLoading, RouteNotFound } from "@/components/admin/route-feedback";

interface RouterContext {
  queryClient: QueryClient;
}

export const Route = createRootRouteWithContext<RouterContext>()({
  component: Outlet,
  pendingComponent: RouteLoading,
  errorComponent: RouteError,
  notFoundComponent: RouteNotFound,
});
