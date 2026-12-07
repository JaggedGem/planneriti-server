import { useQuery } from "@tanstack/react-query";
import { parseISO } from "date-fns";
import { CalendarDays, Plus, X } from "lucide-react";
import { DayPicker } from "react-day-picker";

import { RequestError } from "@/components/admin/feedback";
import { Button } from "@/components/ui/button";

import { overrideListOptions } from "./api";
import { dateKey, displayDate, monthBounds } from "./dates";

const earliestMonth = parseISO("0001-01-01");
const latestMonth = parseISO("9999-12-01");

interface CalendarProps {
  month: Date;
  onMonthChange: (month: Date) => void;
  selected: string | undefined;
  onDateChange: (date: string | undefined) => void;
  onCreate: (date: string) => void;
}

export function OverrideCalendar({ month, onMonthChange, selected, onDateChange, onCreate }: CalendarProps) {
  const overrides = useQuery(overrideListOptions({ ...monthBounds(month), page_size: 31 }));
  const items = overrides.data?.items ?? [];
  const active = items.filter((item) => item.is_active).map((item) => parseISO(item.date));
  const inactive = items.filter((item) => !item.is_active).map((item) => parseISO(item.date));
  const selectedOverride = items.find((item) => item.date === selected);

  return (
    <section className="panel calendar-panel" aria-labelledby="calendar-heading">
      <div className="calendar-heading">
        <CalendarDays size={18} aria-hidden />
        <h2 id="calendar-heading">Calendar</h2>
      </div>
      <div className="calendar-body">
        <DayPicker
          className="override-calendar"
          mode="single"
          weekStartsOn={1}
          month={month}
          startMonth={earliestMonth}
          endMonth={latestMonth}
          onMonthChange={onMonthChange}
          selected={selected ? parseISO(selected) : undefined}
          onSelect={(date) => onDateChange(date && dateKey(date))}
          modifiers={{ active, inactive }}
          modifiersClassNames={{ active: "calendar-active", inactive: "calendar-inactive" }}
          labels={{
            labelDayButton: (date, modifiers) => {
              const status = modifiers.active ? ", active override" : modifiers.inactive ? ", inactive override" : "";
              return `${displayDate(dateKey(date), "EEEE, MMMM d, yyyy")}${modifiers.today ? ", today" : ""}${status}`;
            },
          }}
        />
        {overrides.isError && <RequestError error={overrides.error} retry={() => void overrides.refetch()} />}
      </div>
      <div className="calendar-legend">
        <span><span className="status-dot active" />Active</span>
        <span><span className="status-dot inactive" />Inactive</span>
      </div>
      {selected && (
        <div className="calendar-selection">
          <div>
            <strong>{displayDate(selected)}</strong>
            <Button type="button" size="icon-sm" variant="ghost" aria-label="Clear selected date"
              onClick={() => onDateChange(undefined)}><X aria-hidden /></Button>
          </div>
          {!selectedOverride && overrides.isSuccess && (
            <Button type="button" variant="outline" onClick={() => onCreate(selected)}>
              <Plus aria-hidden /> Add override for this date
            </Button>
          )}
        </div>
      )}
    </section>
  );
}
