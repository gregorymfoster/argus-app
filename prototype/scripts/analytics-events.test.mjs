// What Argus may send to PostHog (src/analytics/events.ts, ADR 0018): reads never become
// events, and free text never leaves. Run: node --test scripts/analytics-events.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { commandEvent, contextFrom, finishedJobs, resultEvent, screenOf, scrub, TRACKED_COMMANDS } from '../src/analytics/events.ts';

test('reads and unknown commands send nothing', () => {
  for (const c of ['photos', 'list_shoots', 'progress', 'queue_status', 'thumbnail', 'render_photo', 'render_detail', 'view_mask', 'read_recipe', 'import_result', 'get_person', 'no_such_command', 'toString', '__proto__']) {
    assert.equal(commandEvent(c, {}, true, 5), null, c);
  }
  assert.ok(!TRACKED_COMMANDS.some((c) => /^(list_|read_|get_|view_|render_)|^(photos|progress|thumbnail|queue_status|photo_states)$/.test(c)));
});

test('usage_log and set_queue only count when they change something', () => {
  assert.equal(commandEvent('usage_log', {}, true, 1), null);
  assert.equal(commandEvent('set_queue', {}, true, 1), null);
  assert.equal(commandEvent('usage_log', { recording: false }, true, 1)?.props.recording, false);
  assert.equal(commandEvent('set_queue', { compute: 'full' }, true, 1)?.props.compute, 'full');
});

test('a flag sends the Verdict and how many Photos, nothing else', () => {
  assert.deepEqual(commandEvent('flag', { ids: [1, 2, 3], verdict: 'pick', reason: 'sharp eyes', label: 'Flagged 3 pick' }, true, 12.4), {
    name: 'photos_flagged',
    props: { photos: 3, verdict: 'pick', command: 'flag', ok: true, ms: 12 },
  });
});

test('free text never leaves', () => {
  const secret = 'Lisbon trip with Ana';
  const cases = [
    ['start_import', { folder: `/Volumes/${secret}`, provider: secret, copy: true }],
    ['set_keywords', { photo_ids: [1], keywords: [secret] }],
    ['set_caption', { photo_ids: [1, 2], text: secret }],
    ['rename_shoot', { shoot_id: 1, name: secret }],
    ['set_api_key', { key: `sk-ant-${secret}` }],
    ['send_to_photos', { to: secret, paths: [`/x/${secret}.jpg`], album: secret }],
    ['as_person', { tool: secret, args: { text: secret } }],
    ['start_run', { kind: secret, label: secret, args: { photo_ids: [1], export: { folder: secret } } }],
    ['save_album', { name: secret, query: secret }],
    ['name_faces', { faces: [{}], name: secret }],
  ];
  for (const [command, args] of cases) {
    const e = commandEvent(command, args, true, 1);
    assert.ok(e, command);
    assert.ok(!JSON.stringify(e).includes('Lisbon') && !JSON.stringify(e).includes('sk-ant'), `${command}: ${JSON.stringify(e)}`);
    for (const v of Object.values(e.props)) assert.ok(['number', 'boolean', 'string'].includes(typeof v));
  }
});

test('known words pass through', () => {
  assert.equal(commandEvent('start_import', { provider: 'ollama', copy: false }, true, 1)?.props.provider, 'ollama');
  assert.equal(commandEvent('send_to_photos', { to: 'google_photos', paths: ['a', 'b'] }, true, 1)?.props.photos, 2);
  assert.equal(commandEvent('as_person', { tool: 'apply_look' }, false, 1)?.props.tool, 'apply_look');
});

test('screens follow the router', () => {
  const cases = { '': 'import', '#/import': 'import', '#/cull': 'library', '#/library': 'library', '#/moments': 'cull', '#/moments/12': 'cull', '#/round/2': 'round', '#/round/2/7': 'round', '#/loupe/7': 'loupe', '#/edit/7': 'edit', '#/compare/1,2': 'cull', '#/moments/sel/1,2': 'cull', '#/people': 'people', '#/people/3': 'people', '#/look': 'library', '#/export': 'export', '#/work': 'work', '#/nonsense': 'import' };
  for (const [hash, screen] of Object.entries(cases)) assert.equal(screenOf(hash), screen, hash);
});

test('an Import sends its outcome once, when it ends', () => {
  assert.equal(resultEvent('import_result', { running: true }), null);
  const e = resultEvent('import_result', { running: false, report: { shoot_id: 3, shoot_name: '2026-10-12_Lisbon-with-Ana', found: 120, imported: 100, duplicates: 20, failed: [{ file: '/Volumes/Ana/DSC1.ARW', error: 'bad' }], total_ms: 25_000 } });
  assert.deepEqual(e, { name: 'import_finished', props: { ok: true, found: 120, imported: 100, duplicates: 20, failed: 1, seconds: 25, ms_per_photo: 250 } });
  assert.deepEqual(resultEvent('import_result', { running: false, error: 'disk gone at /Volumes/Ana' }), { name: 'import_finished', props: { ok: false } });
});

test('an AI cull and a failed export send counts only', () => {
  const cull = resultEvent('cull_shoot', { summary: 'Kept Ana smiling', picks: 30, rejects: 50, unflagged: 20, stacks: 9, rated: 100, stars: [0, 10, 20, 30, 25, 15], best: [4], kept_person_verdicts: 2, kept_person_ratings: 1 });
  assert.equal(cull.props.picks, 30);
  assert.equal(cull.props.stars_5, 15);
  assert.ok(!JSON.stringify(cull).includes('Ana'));
  assert.equal(resultEvent('export_photos', { exported: [{ path: '/x.jpg' }], failed: [] }), null);
  assert.deepEqual(resultEvent('export_photos', { exported: [], failed: [{ error: 'no space on /Volumes/Ana' }] }), { name: 'export_failed', props: { failed: 1, exported: 0 } });
});

test('a background job is reported once, and only if it ended after launch', () => {
  const seen = new Set();
  const since = Date.parse('2026-11-09T20:00:00Z');
  const jobs = [
    { id: 1, kind: 'cull_shoot', status: 'done', done: 100, total: 100, created_at: '2026-11-09T20:00:00Z', started_at: '2026-11-09T20:01:00Z', finished_at: '2026-11-09T20:03:30Z', error: null, interrupted: null },
    { id: 2, kind: 'suggest', status: 'failed', created_at: '2026-11-09T19:00:00Z', started_at: '2026-11-09T19:00:00Z', finished_at: '2026-11-09T19:10:00Z', error: 'model gone' },
    { id: 3, kind: 'previews', status: 'running', started_at: '2026-11-09T20:01:00Z', finished_at: null },
    { id: 4, kind: 'Ana stuff', status: 'failed', started_at: '2026-11-09T20:01:00Z', finished_at: '2026-11-09T20:02:00Z', error: 'x', interrupted: '2026-11-09T20:01:30Z' },
  ];
  const out = finishedJobs(jobs, seen, since);
  assert.deepEqual(out, [
    { name: 'job_finished', props: { kind: 'cull_shoot', status: 'done', done: 100, total: 100, run_seconds: 150, wait_seconds: 60, had_error: false, resumed: false } },
    { name: 'job_finished', props: { kind: 'other', status: 'failed', run_seconds: 60, had_error: true, resumed: true } },
  ]);
  assert.deepEqual(finishedJobs(jobs, seen, since), []);
});

test('context comes from reads, as numbers and known words', () => {
  assert.deepEqual(contextFrom('list_shoots', {}, [{ photos: 10, name: 'Ana' }, { photos: 5 }]), { library_shoots: 2, library_photos: 15 });
  assert.deepEqual(contextFrom('photos', { shoot_id: 1 }, [{}, {}, {}]), { shoot_photos: 3 });
  assert.equal(contextFrom('photos', { person_id: 1 }, [{}]), null);
  assert.deepEqual(contextFrom('providers', {}, { default: 'claude-code', providers: [] }), { provider: 'claude-code' });
});

test('error messages lose paths and quoted names', () => {
  const s = scrub(`Couldn't read /Volumes/Ana's Card/DCIM/DSC0001.ARW for Shoot "2026-10-12_Lisbon-with-Ana": No such file`);
  assert.ok(!s.includes('Lisbon') && !s.includes('DSC0001') && !s.includes('DCIM'), s);
  assert.match(s, /No such file/);
  assert.equal(scrub('engine call timed out after 90 s'), 'engine call timed out after 90 s');
});
