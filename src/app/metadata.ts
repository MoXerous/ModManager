import { useSyncExternalStore } from 'react';

import type { MetadataDto } from '../bindings/MetadataDto';
import { getMetadata, refreshMetadata } from '../lib/ipc';
import { GAME_VERSIONS, LOADERS } from './gameTarget';

type Listener = () => void;

/** The offline defaults, until the one startup refresh replaces them. Copies,
 *  not the readonly constants: the DTO owns mutable string arrays. */
function fallback(): MetadataDto {
  return {
    gameVersions: [...GAME_VERSIONS],
    loaders: [...LOADERS],
    fetchedAt: '',
    source: 'fallback',
  };
}

let current: MetadataDto = fallback();
const listeners = new Set<Listener>();

function subscribe(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function get(): MetadataDto {
  return current;
}

function commit(next: MetadataDto): void {
  current = next;
  for (const listener of listeners) {
    listener();
  }
}

export const metadataStore = {
  get,
  subscribe,
  /** The ONE Modrinth fetch per app open. Deliberately non-blocking at startup. */
  async bootstrap(): Promise<void> {
    try {
      const next = await refreshMetadata();
      if (next.source !== 'fallback') commit(next);
    } catch {
      // Keep the rich local defaults: a fallback must never wipe the lists.
    }
  },
  /** Re-read the snapshot core persisted, without touching the network. */
  async reload(): Promise<void> {
    try {
      const next = await getMetadata();
      if (next.source !== 'fallback') commit(next);
    } catch {
      // Keep the last good snapshot.
    }
  },
};

/** A stable snapshot for React: `current` is only replaced on a commit. */
export function useMetadata(): MetadataDto {
  return useSyncExternalStore(subscribe, get, get);
}
