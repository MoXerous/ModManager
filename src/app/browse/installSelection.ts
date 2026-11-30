import type { ProjectDto } from '../../bindings/ProjectDto.ts';
import type { ProviderId } from '../gameTarget.ts';
import type { SelectedEntry } from './selectionStore.ts';

/**
 * The ticks the plan can take: `build_install_plan` answers for one provider
 * at a time, so the bulk action installs exactly what the screen is showing
 * and never drags a CurseForge id into a Modrinth request (or the reverse).
 *
 * The order is the tick order, which is the order the Selected tab lists.
 * A pure function on purpose: the bulk action's one behavioural claim — every
 * selected id reaches the plan — is testable without a DOM.
 */
export function planProjectsFor(
  entries: readonly SelectedEntry[],
  provider: ProviderId,
): ProjectDto[] {
  const projects: ProjectDto[] = [];
  for (const entry of entries) {
    if (entry.project.providerId === provider) {
      projects.push(entry.project);
    }
  }
  return projects;
}

/**
 * The ids the plan and the install request carry, in the displayed order.
 *
 * One mapping for every door: BrowsePage counts the bulk action through it,
 * and InstallPlanDialog builds both `build_install_plan` and `execute_install`
 * with it. A batch narrowed to `projects[0].id` is the bug this function
 * exists to make impossible to reintroduce quietly.
 */
export function planIds(projects: ProjectDto[]): string[] {
  return projects.map((project) => project.id);
}
