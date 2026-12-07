import { CalendarRange } from "lucide-react";

export function Brand() {
  return (
    <div className="brand">
      <span className="brand-mark"><CalendarRange size={21} aria-hidden /></span>
      <span>
        <span className="brand-name">PlannerITI</span>
        <span className="brand-caption">Administration</span>
      </span>
    </div>
  );
}
