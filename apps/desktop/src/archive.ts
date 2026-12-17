// Archived projects are kept in Continuum's database (schema v11): archiving
// only hides a project, and RESTORE brings it back as it was.

/** The projects the PROJECTS drawer lists: active ones, or the archive. */
export function projectList<T extends { id: string }>(
  active: T[], archived: T[], showArchived: boolean,
): T[] {
  return showArchived ? archived : active;
}

/**
 * The project to keep open after the project list reloads: the open one, if
 * it is still active (not archived or gone), else none.
 */
export function stillOpen(selected: string | null, active: { id: string }[]): string | null {
  return selected && active.some(project => project.id === selected) ? selected : null;
}
