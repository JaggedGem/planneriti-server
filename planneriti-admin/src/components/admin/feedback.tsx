import { AlertCircle, LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { requestErrorMessage } from "@/lib/api/error";

export function RequestError({ error, retry }: { error: unknown; retry?: () => void }) {
  return (
    <div className="request-error" role="alert">
      <AlertCircle size={17} aria-hidden />
      <span>{requestErrorMessage(error)}</span>
      {retry && <Button type="button" variant="outline" onClick={retry}>Try again</Button>}
    </div>
  );
}

export function Loading({ children }: { children: string }) {
  return (
    <div className="loading-state" role="status">
      <LoaderCircle size={18} className="motion-safe:animate-spin" aria-hidden />
      {children}
    </div>
  );
}
