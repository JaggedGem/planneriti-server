import { queryOptions } from "@tanstack/react-query";

import { getSession } from "./api";

export const authKeys = {
  all: ["auth"] as const,

  session: () => [...authKeys.all, "session"] as const,
};

export const sessionQueryOptions = queryOptions({
  queryKey: authKeys.session(),

  queryFn: ({ signal }) => getSession(signal),

  staleTime: 30_000,
  retry: false,
});
