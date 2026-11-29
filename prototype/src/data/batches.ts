// Undoing an AI batch (`undo_batch`) and reading a Photo's History (`list_versions`).

import { call } from './backend';
import type { Recipe } from '../domain/types';

export interface UndoReport {
  label: string;
  recipes: number[];
  verdicts: number[];
  ratings?: number[];
  looks: number;
}

export interface EngineVersion {
  version: number;
  author: 'ai' | 'person';
  batch_id: number | null;
  label: string | null;
  at: string;
  recipe: Recipe;
}

export function undoBatch(batchId: number): Promise<UndoReport> {
  return call<UndoReport>('undo_batch', { batch_id: batchId });
}

export function listVersions(photoId: string): Promise<EngineVersion[]> {
  return call<EngineVersion[]>('list_versions', { photo_id: Number(photoId) });
}
