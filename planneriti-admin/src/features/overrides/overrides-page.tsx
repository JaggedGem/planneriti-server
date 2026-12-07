import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { parseISO } from "date-fns";
import { CalendarDays, CalendarRange, ChevronLeft, ChevronRight, ListFilter, MoreHorizontal, Pencil, Plus, Search, Trash2 } from "lucide-react";
import { useRef, useState, type FormEvent } from "react";
import { toast } from "sonner";

import { Loading, RequestError } from "@/components/admin/feedback";
import { AlertDialog, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { ApiError, isUnauthorized, requestErrorMessage } from "@/lib/api/error";
import { maxBytes } from "@/lib/validation";

import { bulkDeleteOverrides, bulkSetOverrideStatus, deleteOverride, overrideKeys, overrideListOptions, updateOverride, type ListFilters } from "./api";
import { dateKey, displayDate } from "./dates";
import { OverrideCalendar } from "./override-calendar";
import { OverrideEditor, type EditorTarget } from "./override-editor";
import { maxSearchBytes, modeNames, scheduleDate, type Override } from "./schema";

const pageSize = 10;
const noFilters: ListFilters = { direction: "desc" };
type DeleteTarget = { ids: number[]; date?: string };

export function OverridesPage() {
  const client = useQueryClient();
  const [filters, setFilters] = useState<ListFilters>(noFilters);
  const [page, setPage] = useState(1);
  const [search, setSearch] = useState("");
  const [searchError, setSearchError] = useState("");
  const [date, setDate] = useState<string>();
  const [month, setMonth] = useState(() => new Date());
  const [selected, setSelected] = useState<number[]>([]);
  const [editor, setEditor] = useState<EditorTarget>();
  const [deleteTarget, setDeleteTarget] = useState<DeleteTarget>();
  const focusTarget = useRef<HTMLElement | null>(null);
  const addButton = useRef<HTMLButtonElement>(null);

  const list = useQuery({
    ...overrideListOptions({ ...filters, page, page_size: pageSize }),
    placeholderData: keepPreviousData,
  });
  const data = list.data;
  const items = data?.items ?? [];
  const total = data?.total ?? 0;
  const pageCount = Math.max(1, Math.ceil(total / (data?.page_size ?? pageSize)));
  const visibleSelection = items.filter((item) => selected.includes(item.id)).map((item) => item.id);
  const allSelected = items.length > 0 && visibleSelection.length === items.length;
  const hasFilters = !!(filters.search || filters.start_date || filters.end_date || filters.is_active !== undefined);

  if (data && !list.isPlaceholderData && page > pageCount) {
    setPage(pageCount);
    setSelected([]);
  }

  function refresh() {
    void client.invalidateQueries({ queryKey: overrideKeys.lists });
  }

  const status = useMutation({
    mutationFn: async ({ ids, active, bulk }: { ids: number[]; active: boolean; bulk: boolean }) => {
      if (bulk) return bulkSetOverrideStatus(ids, active);
      await updateOverride(ids[0], { is_active: active });
      return { affected: 1, unchanged: 0, not_found_ids: [] };
    },
    onSuccess: (result, { active }) => {
      setSelected([]);
      refresh();
      const verb = active ? "activated" : "deactivated";
      if (result.affected > 0) toast.success(`${result.affected} ${result.affected === 1 ? "override" : "overrides"} ${verb}.`);
      if (result.unchanged) toast.info(`${result.unchanged} already ${active ? "active" : "inactive"}.`);
      if (result.not_found_ids.length) toast.warning(`${result.not_found_ids.length} no longer available.`);
    },
    onError: (error) => {
      if (error instanceof ApiError && error.status === 404) refresh();
      if (!isUnauthorized(error)) toast.error(requestErrorMessage(error));
    },
  });
  const remove = useMutation({
    mutationFn: async ({ ids, date }: DeleteTarget) => {
      if (date) {
        try {
          await deleteOverride(ids[0]);
          return { affected: 1, not_found_ids: [] };
        } catch (error) {
          if (error instanceof ApiError && error.status === 404) return { affected: 0, not_found_ids: ids };
          throw error;
        }
      }
      return bulkDeleteOverrides(ids);
    },
    onSuccess: (result, { ids }) => {
      for (const id of ids) client.removeQueries({ queryKey: overrideKeys.detail(id) });
      setDeleteTarget(undefined);
      setSelected([]);
      refresh();
      if (result.affected > 0) toast.success(`${result.affected} ${result.affected === 1 ? "override" : "overrides"} deleted.`);
      if (result.not_found_ids.length) toast.warning(`${result.not_found_ids.length} already removed.`);
    },
  });
  const busy = status.isPending || remove.isPending || list.isPlaceholderData;

  function updateFilters(next: ListFilters) {
    setFilters(next);
    setPage(1);
    setSelected([]);
  }

  function selectDate(next: string | undefined) {
    setDate(next);
    updateFilters({ ...filters, start_date: next, end_date: next });
  }

  function resetFilters() {
    setDate(undefined);
    setSearch("");
    setSearchError("");
    updateFilters(noFilters);
  }

  function submitSearch(event: FormEvent) {
    event.preventDefault();
    const value = search.trim();
    if (!maxBytes(maxSearchBytes)(value) || value.includes("\0")) {
      setSearchError("Search can contain up to 256 bytes.");
      return;
    }
    setSearchError("");
    updateFilters({ ...filters, search: value || undefined });
  }

  function rememberFocus() {
    focusTarget.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  }

  function restoreFocus() {
    const trigger = focusTarget.current;
    if (trigger?.isConnected) trigger.focus();
    else addButton.current?.focus();
  }

  function openEditor(target: EditorTarget) {
    rememberFocus();
    setEditor(target);
  }

  function openDelete(target: DeleteTarget) {
    rememberFocus();
    remove.reset();
    setDeleteTarget(target);
  }

  function saved(item: Override) {
    client.setQueryData(overrideKeys.detail(item.id), item);
    if (editor && "date" in editor) {
      setSearch("");
      setSearchError("");
      setMonth(parseISO(item.date));
      setDate(item.date);
      updateFilters({ ...noFilters, start_date: item.date, end_date: item.date });
      toast.success("Override created.");
    } else {
      toast.success("Override saved.");
    }
    setEditor(undefined);
    refresh();
  }

  return (
    <>
      <div className="workspace-heading">
        <div>
          <h1>Schedule overrides</h1>
          <p>Adjust class times, recover lessons, or cancel classes for a specific date.</p>
        </div>
        <Button type="button" className="primary-action" ref={addButton}
          onClick={() => openEditor({ date: date ?? dateKey(new Date()) })}>
          <Plus aria-hidden /> New override
        </Button>
      </div>
      <div className="workspace-grid">
        <section className="panel overrides-panel" aria-labelledby="overrides-heading">
          <div className="panel-heading">
            <h2 id="overrides-heading">Overrides</h2>
            {data && <span className="result-count">{total.toLocaleString()} {total === 1 ? "result" : "results"}</span>}
          </div>
          <div className="list-controls">
            <form className="search-form" role="search" onSubmit={submitSearch}>
              <label htmlFor="override-search" className="sr-only">Search by reason</label>
              <div className="search-control">
                <Search size={16} aria-hidden />
                <input id="override-search" className="field-control" type="search" placeholder="Search by reason…"
                  value={search} aria-invalid={!!searchError} aria-describedby={searchError ? "search-error" : undefined}
                  onChange={(event) => { setSearch(event.target.value); setSearchError(""); }} />
              </div>
              <Button type="submit" variant="outline">Search</Button>
            </form>
            <div className="list-filters">
              <select className="field-control table-select" aria-label="Filter by status"
                value={filters.is_active === undefined ? "" : String(filters.is_active)}
                onChange={(event) => updateFilters({ ...filters, is_active: event.target.value === "" ? undefined : event.target.value === "true" })}>
                <option value="">All statuses</option>
                <option value="true">Active</option>
                <option value="false">Inactive</option>
              </select>
              <DateRangeFilter start={filters.start_date} end={filters.end_date} onApply={(start_date, end_date) => {
                setDate(undefined);
                updateFilters({ ...filters, start_date, end_date });
              }} />
            </div>
          </div>
          {searchError && <p className="filter-error field-error" id="search-error" role="alert">{searchError}</p>}
          {(hasFilters || visibleSelection.length > 0) && (
            <div className="list-summary">
              {visibleSelection.length > 0 ? (
                <div className="bulk-actions">
                  <span>{visibleSelection.length} selected</span>
                  <Button type="button" size="sm" variant="outline" disabled={busy}
                    onClick={() => status.mutate({ ids: visibleSelection, active: true, bulk: true })}>Activate</Button>
                  <Button type="button" size="sm" variant="outline" disabled={busy}
                    onClick={() => status.mutate({ ids: visibleSelection, active: false, bulk: true })}>Deactivate</Button>
                  <Button type="button" size="sm" variant="destructive" disabled={busy}
                    onClick={() => openDelete({ ids: visibleSelection })}>Delete selected</Button>
                </div>
              ) : (
                <span>{date ? displayDate(date) : describeRange(filters) ?? "Filters applied"}</span>
              )}
              {hasFilters && <Button type="button" size="sm" variant="ghost" onClick={resetFilters}>Clear filters</Button>}
            </div>
          )}

          {list.isError && <div className="list-error"><RequestError error={list.error} retry={() => void list.refetch()} /></div>}
          {list.isPending ? (
            <Loading>Loading overrides…</Loading>
          ) : items.length ? (
            <div className="table-wrap" aria-busy={list.isFetching}>
              <table className="overrides-table">
                <thead>
                  <tr>
                    <th scope="col" className="select-cell">
                      <Checkbox aria-label="Select all overrides on this page" disabled={busy}
                        checked={allSelected ? true : visibleSelection.length ? "indeterminate" : false}
                        onCheckedChange={(checked) => setSelected(checked ? items.map((item) => item.id) : [])} />
                    </th>
                    <th scope="col" className="date-cell" aria-sort={filters.direction === "asc" ? "ascending" : "descending"}>
                      <button type="button" className="sort-button"
                        onClick={() => updateFilters({ ...filters, direction: filters.direction === "asc" ? "desc" : "asc" })}>
                        Date <span aria-hidden>{filters.direction === "asc" ? "↑" : "↓"}</span>
                      </button>
                    </th>
                    <th scope="col" className="type-cell">Type</th>
                    <th scope="col" className="reason-cell">Reason</th>
                    <th scope="col" className="status-cell">Status</th>
                    <th scope="col" className="menu-cell"><span className="sr-only">Actions</span></th>
                  </tr>
                </thead>
                <tbody>
                  {items.map((item) => (
                    <tr key={item.id} data-selected={visibleSelection.includes(item.id) || undefined}>
                      <td className="select-cell">
                        <Checkbox aria-label={`Select override for ${displayDate(item.date)}`}
                          checked={visibleSelection.includes(item.id)} disabled={busy}
                          onCheckedChange={(checked) => setSelected((previous) =>
                            checked ? [...previous, item.id] : previous.filter((id) => id !== item.id))} />
                      </td>
                      <th scope="row" className="date-cell">
                        <button type="button" className="date-link" disabled={busy}
                          onClick={() => openEditor({ id: item.id })}>{displayDate(item.date, "MMM d, yyyy")}</button>
                        <span className="row-weekday">{displayDate(item.date, "EEEE")}</span>
                        <span className="compact-details">{modeNames[item.mode]}{item.reason ? ` · ${item.reason}` : ""}</span>
                      </th>
                      <td className="type-cell">{modeNames[item.mode]}</td>
                      <td className="reason-cell"><span title={item.reason || undefined}>{item.reason || "—"}</span></td>
                      <td className="status-cell">
                        <span className={`status-pill ${item.is_active ? "active" : "inactive"}`}>
                          <span className={`status-dot ${item.is_active ? "active" : "inactive"}`} />
                          {item.is_active ? "Active" : "Inactive"}
                        </span>
                      </td>
                      <td className="menu-cell">
                        <DropdownMenu>
                          <DropdownMenuTrigger asChild>
                            <Button type="button" variant="ghost" size="icon" disabled={busy}
                              aria-label={`Actions for ${displayDate(item.date)}`}><MoreHorizontal aria-hidden /></Button>
                          </DropdownMenuTrigger>
                          <DropdownMenuContent align="end">
                            <DropdownMenuItem onSelect={() => openEditor({ id: item.id })}><Pencil aria-hidden /> Edit override</DropdownMenuItem>
                            <DropdownMenuItem onSelect={() => status.mutate({ ids: [item.id], active: !item.is_active, bulk: false })}>
                              {item.is_active ? "Deactivate" : "Activate"}
                            </DropdownMenuItem>
                            <DropdownMenuSeparator />
                            <DropdownMenuItem variant="destructive" onSelect={() => openDelete({ ids: [item.id], date: item.date })}>
                              <Trash2 aria-hidden /> Delete override
                            </DropdownMenuItem>
                          </DropdownMenuContent>
                        </DropdownMenu>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : !list.isError && (
            <div className="empty-state">
              <div className="empty-icon"><CalendarRange aria-hidden /></div>
              <h3>{hasFilters ? "No matching overrides" : "No overrides yet"}</h3>
              <p>{hasFilters ? "Try a different search or date." : "Create an override to change the schedule for a date."}</p>
              {hasFilters ? (
                <Button type="button" variant="outline" onClick={resetFilters}>Clear filters</Button>
              ) : (
                <Button type="button" variant="outline" onClick={() => openEditor({ date: date ?? dateKey(new Date()) })}>
                  <Plus aria-hidden /> Create an override
                </Button>
              )}
            </div>
          )}

          {data && total > 0 && (
            <div className="list-footer">
              <span aria-live="polite">
                {(data.page - 1) * data.page_size + 1}–{Math.min(data.page * data.page_size, total)} of {total}
              </span>
              <nav className="pagination" aria-label="Overrides pagination">
                <Button type="button" variant="outline" size="icon" aria-label="Previous page" disabled={busy || page <= 1}
                  onClick={() => { setSelected([]); setPage(page - 1); }}><ChevronLeft aria-hidden /></Button>
                <span>{data.page} / {pageCount}</span>
                <Button type="button" variant="outline" size="icon" aria-label="Next page" disabled={busy || page >= pageCount}
                  onClick={() => { setSelected([]); setPage(page + 1); }}><ChevronRight aria-hidden /></Button>
              </nav>
            </div>
          )}
        </section>
        <OverrideCalendar month={month} selected={date} onMonthChange={setMonth}
          onDateChange={selectDate} onCreate={(selectedDate) => openEditor({ date: selectedDate })} />
      </div>

      {editor && <OverrideEditor target={editor} onClose={() => setEditor(undefined)} onSaved={saved} restoreFocus={restoreFocus} />}

      <AlertDialog open={!!deleteTarget} onOpenChange={(open) => { if (!open && !remove.isPending) setDeleteTarget(undefined); }}>
        <AlertDialogContent onCloseAutoFocus={(event) => { event.preventDefault(); restoreFocus(); }}>
          <AlertDialogHeader>
            <AlertDialogTitle>{deleteTarget?.date ? "Delete override?" : "Delete selected overrides?"}</AlertDialogTitle>
            <AlertDialogDescription>
              {deleteTarget?.date ? `Remove the override for ${displayDate(deleteTarget.date)}.` : `Remove ${deleteTarget?.ids.length ?? 0} selected overrides.`}
              {" "}This action is permanent.
            </AlertDialogDescription>
          </AlertDialogHeader>
          {remove.isError && <RequestError error={remove.error} />}
          <AlertDialogFooter>
            <AlertDialogCancel disabled={remove.isPending}>Cancel</AlertDialogCancel>
            <Button type="button" variant="destructive" disabled={remove.isPending}
              onClick={() => { if (deleteTarget) remove.mutate(deleteTarget); }}>
              {remove.isPending ? "Deleting…" : "Delete"}
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}

function describeRange({ start_date, end_date }: ListFilters) {
  if (start_date && end_date) {
    return `${displayDate(start_date, "MMM d, yyyy")} – ${displayDate(end_date, "MMM d, yyyy")}`;
  }
  if (start_date) return `From ${displayDate(start_date)}`;
  if (end_date) return `Through ${displayDate(end_date)}`;
  return undefined;
}

function DateRangeFilter({ start, end, onApply }: {
  start?: string;
  end?: string;
  onApply: (start?: string, end?: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const [first, setFirst] = useState("");
  const [last, setLast] = useState("");
  const [error, setError] = useState("");

  function apply(event: FormEvent) {
    event.preventDefault();
    if ([first, last].some((value) => value && !scheduleDate.safeParse(value).success)) {
      setError("Use dates with a year between 1 and 9999.");
      return;
    }
    if (first && last && first > last) {
      setError("The end date must be on or after the start date.");
      return;
    }
    onApply(first || undefined, last || undefined);
    setOpen(false);
  }

  return (
    <Popover open={open} onOpenChange={(next) => {
      if (next) { setFirst(start ?? ""); setLast(end ?? ""); setError(""); }
      setOpen(next);
    }}>
      <PopoverTrigger asChild>
        <Button type="button" variant="outline" className="range-trigger"><ListFilter aria-hidden /> Date range</Button>
      </PopoverTrigger>
      <PopoverContent align="end" className="date-popover" aria-label="Filter by date range">
        <form className="range-form" noValidate onSubmit={apply}>
          <label className="form-field">From <input type="date" className="field-control" value={first}
            onChange={(event) => setFirst(event.target.value)} /></label>
          <label className="form-field">To <input type="date" className="field-control" value={last}
            onChange={(event) => setLast(event.target.value)} /></label>
          {error && <p className="field-error" role="alert">{error}</p>}
          <div className="range-actions">
            <Button type="button" variant="ghost" onClick={() => { onApply(); setOpen(false); }}>Clear</Button>
            <Button type="submit"><CalendarDays aria-hidden /> Apply dates</Button>
          </div>
        </form>
      </PopoverContent>
    </Popover>
  );
}
