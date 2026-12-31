// Models that are a one-time download into the models folder (engine `meaning_model`,
// `deep_models`). The prototype's demo has them installed.

import { LIVE } from './live';
import { usePoll } from './poll';

export interface ModelStatus {
  installed: boolean;
  bytes: number;
  have_bytes: number;
  folder: string;
}

const DEMO: ModelStatus = { installed: true, bytes: 92_154_173, have_bytes: 92_154_173, folder: '~/Library/Application Support/Argus/models' };

/** Deep mode's selection model (SAM); undefined until the engine answers. */
export function useDeepModels(): ModelStatus | undefined {
  const live = usePoll<ModelStatus>(LIVE ? 'deep_models' : null, {}, 15000);
  return LIVE ? live : DEMO;
}
