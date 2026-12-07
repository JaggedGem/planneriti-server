import { useMutation, useQuery } from "@tanstack/react-query";
import { getRouteApi, Navigate, Outlet } from "@tanstack/react-router";
import { CalendarDays, ChevronRight, LogOut } from "lucide-react";
import { useEffect } from "react";
import { toast } from "sonner";

import { clearSession } from "@/app/query-client";
import { Brand } from "@/components/admin/brand";
import { Button } from "@/components/ui/button";
import { logout } from "@/features/auth/api";
import { sessionQueryOptions } from "@/features/auth/queries";
import { isUnauthorized, requestErrorMessage } from "@/lib/api/error";

const route = getRouteApi("/_authenticated");

export function AuthenticatedLayout() {
  const { queryClient, session: initialSession } = route.useRouteContext();
  const { data: session } = useQuery({ ...sessionQueryOptions, initialData: initialSession });
  const signOut = useMutation({
    mutationFn: logout,
    onSuccess: () => clearSession(queryClient),
    onError: (error) => {
      if (!isUnauthorized(error)) toast.error(requestErrorMessage(error));
    },
  });
  const expiry = session?.expires_at;

  useEffect(() => {
    if (!expiry) return;
    const expiresAt = Date.parse(expiry);
    let timer: ReturnType<typeof setTimeout>;
    function checkExpiry() {
      const remaining = expiresAt - Date.now();
      if (remaining <= 0) clearSession(queryClient);
      else timer = setTimeout(checkExpiry, Math.min(remaining, 2_147_000_000));
    }
    checkExpiry();
    return () => clearTimeout(timer);
  }, [expiry, queryClient]);

  if (!session) return <Navigate to="/login" replace />;

  return (
    <div className="admin-shell">
      <a href="#main-content" className="skip-link">Skip to schedule</a>
      <aside className="sidebar">
        <Brand />
        <div className="sidebar-current">
          <CalendarDays size={18} aria-hidden />
          <span>Schedule overrides</span>
        </div>
        <div className="sidebar-account">
          <span className="account-avatar" aria-hidden>{Array.from(session.username)[0]?.toUpperCase()}</span>
          <span className="account-name" title={session.username}>{session.username}</span>
          <Button type="button" size="icon" variant="ghost" aria-label="Sign out" title="Sign out"
            disabled={signOut.isPending} onClick={() => signOut.mutate()}><LogOut aria-hidden /></Button>
        </div>
      </aside>
      <div className="admin-main">
        <header className="topbar">
          <span>Schedule</span> <ChevronRight size={14} aria-hidden /> <strong>Overrides</strong>
        </header>
        <main id="main-content" className="workspace" tabIndex={-1}><Outlet /></main>
      </div>
    </div>
  );
}
