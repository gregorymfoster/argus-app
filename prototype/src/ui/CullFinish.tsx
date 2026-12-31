import { useLayoutEffect, useRef } from 'react';
import { Repeat } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { peekEdited } from '../data/editedThumbs';
import { PHOTO_BY_ID } from '../data/shoot';
import { finishIds, type Moment } from '../domain/moments';
import type { Photo } from '../domain/types';
import { go } from '../router';
import { EmptyState } from './Empty';
import { Kbd } from './kit';
import { calm } from './motion';
import { PhotoView } from './PhotoView';

type Landing = { id: string; src?: string; rect?: DOMRect };

/** Keep the exact pixels that were in view. Never wait for a render to finish Cull. */
export function landingFor(id: string): Landing {
  if (calm() || document.hidden) return { id };
  const img = document.querySelector<HTMLImageElement>(`.burst-cell [data-photo-id="${CSS.escape(id)}"] img`);
  if (!img?.naturalWidth) return { id };
  const rect = img.getBoundingClientRect();
  const bounds = img.closest('.burst-body')?.getBoundingClientRect();
  if (!bounds || rect.top < bounds.top || rect.bottom > bounds.bottom) return { id };
  return { id, src: img.currentSrc || img.src, rect };
}

function Strip({ ids, landing }: { ids: string[]; landing?: Landing }) {
  const strip = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!landing?.rect || !strip.current || calm() || document.hidden) return;
    const { rect: from, id } = landing;
    const el = strip.current.querySelector<HTMLElement>(`[data-photo-id="${CSS.escape(id)}"]`);
    if (!el) return;
    const to = el.getBoundingClientRect();
    // Both boxes contain the frame. Scale the visible image uniformly, including
    // a portrait letterboxed between two landscapes in the Survey.
    const dx = from.x + from.width / 2 - to.x - to.width / 2;
    const dy = from.y + from.height / 2 - to.y - to.height / 2;
    const scale = Math.min(from.width / to.width, from.height / to.height);
    if (!(scale > 0 && Number.isFinite(scale))) return;
    const flight = el.animate([{ transform: `translate(${dx}px, ${dy}px) scale(${scale})` }, { transform: 'none' }],
      { duration: 300, easing: 'cubic-bezier(.22,.76,.25,1)' });
    const cancel = () => flight.cancel();
    window.addEventListener('resize', cancel);
    window.addEventListener('keydown', cancel, true);
    return () => {
      cancel();
      window.removeEventListener('resize', cancel);
      window.removeEventListener('keydown', cancel, true);
    };
  }, [landing]);
  return (
    <div className="finish-strip" ref={strip} aria-label="Kept Photos">
      {ids.map((id) => {
        const p = PHOTO_BY_ID[id];
        const src = landing?.id === id ? landing.src : null;
        return <PhotoView key={id} photo={p} size="tile" rendered={src ?? peekEdited(p)} className={src ? 'landing' : ''} />;
      })}
    </div>
  );
}

export function CullFinish({ list, keepers, pass, landing, nextRound }: {
  list: Moment[]; keepers: Photo[]; pass: number; landing?: Landing; nextRound: () => void;
}) {
  const count = keepers.length;
  const total = list.reduce((n, m) => n + m.photoIds.length, 0);
  const title = pass > 1 ? `Round ${pass} done: ${count} of ${total} kept`
    : `${count || 'No'} ${count === 1 ? 'Pick' : 'Picks'} from ${total} ${total === 1 ? 'Photo' : 'Photos'}`;
  return (
    <div className="finish" data-testid="bursts-done">
      {count > 0 && <Strip ids={finishIds(list, keepers, landing?.id)} landing={landing} />}
      <EmptyState art={count ? undefined : 'culled'} title={title}>
        {count > 1 && <span>Another round narrows the set. Cuts stay Picks.</span>}
        <div className="finish-actions">
          {count > 0 && (
            <Button variant="default" onClick={() => go({ name: 'edit', id: keepers[0].id })} data-testid="edit-picks">
              {count === 1 ? 'Edit Pick' : 'Edit Picks'}
            </Button>
          )}
          {count > 1 && (
            <Button variant="outline" onClick={nextRound} data-testid="next-round">
              <Repeat size={12} /> Start Round {pass + 1} <Kbd>R</Kbd>
            </Button>
          )}
          <Button variant={count ? 'ghost' : 'default'} onClick={() => go({ name: 'cull' })}>
            {count ? 'Library' : 'Review Shoot'} <Kbd>Esc</Kbd>
          </Button>
        </div>
      </EmptyState>
    </div>
  );
}
