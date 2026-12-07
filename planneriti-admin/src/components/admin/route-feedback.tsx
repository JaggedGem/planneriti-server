import { Link, useRouter, type ErrorComponentProps } from "@tanstack/react-router";

import { Button } from "@/components/ui/button";

import { Brand } from "./brand";
import { Loading, RequestError } from "./feedback";

export function RouteLoading() {
  return <main className="standalone"><Loading>Loading PlannerITI…</Loading></main>;
}

export function RouteNotFound() {
  return (
    <main className="standalone">
      <section className="standalone-card">
        <Brand />
        <h1>Page unavailable</h1>
        <Button asChild><Link to="/">Back to schedule</Link></Button>
      </section>
    </main>
  );
}

export function RouteError({ error, reset }: ErrorComponentProps) {
  const router = useRouter();

  return (
    <main className="standalone">
      <section className="standalone-card">
        <Brand />
        <h1>Unable to load PlannerITI</h1>
        <RequestError error={error} retry={() => void router.invalidate().then(reset)} />
      </section>
    </main>
  );
}
