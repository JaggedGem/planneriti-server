import { MutationCache, QueryCache, QueryClient } from "@tanstack/react-query";

import { authKeys } from "@/features/auth/queries";
import { ApiError, isUnauthorized } from "@/lib/api/error";

const privateQueries = { queryKey: ["overrides"] } as const;

function clearPrivateQueries(client: QueryClient) {
  void client.cancelQueries(privateQueries).then(() => {
    if (client.getQueryData(authKeys.session()) === null) client.removeQueries(privateQueries);
  });
}

export function clearSession(client: QueryClient) {
  client.setQueryData(authKeys.session(), null);
  clearPrivateQueries(client);
}

export const queryClient = new QueryClient({
  queryCache: new QueryCache({
    onSuccess: (data, query) => {
      if (data === null && query.queryKey[0] === authKeys.all[0]) clearPrivateQueries(queryClient);
    },
    onError: (error) => {
      if (isUnauthorized(error)) clearSession(queryClient);
    },
  }),
  mutationCache: new MutationCache({
    onError: (error, _variables, _result, mutation) => {
      if (!mutation.meta?.isLogin && isUnauthorized(error)) clearSession(queryClient);
    },
  }),
  defaultOptions: {
    queries: {
      staleTime: 30_000,
      gcTime: 5 * 60_000,
      retry: (count, error) => count < 1 && !(error instanceof ApiError && error.status < 500),
      refetchOnWindowFocus: true,
    },
    mutations: { retry: false },
  },
});
