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
