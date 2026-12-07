import { createFileRoute } from "@tanstack/react-router";

import { Button } from "@/components/ui/button";

export const Route = createFileRoute("/")({
  component: HomePage,
});

function HomePage() {
  return (
    <main className='flex min-h-svh flex-col items-center justify-center gap-4'>
      <h1 className='text-3xl font-semibold'>PlannerITI Admin</h1>

      <p className='text-muted-foreground'>Schedule administration</p>

      <Button>Get started</Button>
    </main>
  );
}
