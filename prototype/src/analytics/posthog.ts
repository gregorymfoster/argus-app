// The real Analytics: PostHog, US cloud, the one project every Greg app shares (id 723367),
// every event tagged app=argus. Loaded only by the released app (analytics.ts).
//
// Free tier (Greg, 2026-11-09: "keep all in free tier", then "log the maximum useful data"):
// about 1M events, 5K replays and 100K exceptions a month, for all his apps together. Argus has
// one heavy user, so it can afford clicks, changes, submits, rage and dead clicks, every action
// and outcome. What stays off is what costs events without helping debug: page-leave (the next
// $pageview already carries the time on the last screen), heatmaps, web vitals, surveys and
// experiments, and person profiles (events stay anonymous, the cheaper kind).
//
// Session replay carries the most: the screen, the console (so a replay shows the warnings and
// errors around a bug) and network timing, all inside the replay and so free of event cost.
// Every input is masked and canvas is skipped, so a replay never holds what was typed or a
// photo's pixels (previews are argus:// URLs that only this Mac can load).
//
// The recorder and exception capture are bundled, not fetched from PostHog's CDN at runtime.

import posthog from 'posthog-js/dist/module.no-external';
import 'posthog-js/dist/posthog-recorder';
import 'posthog-js/dist/exception-autocapture';
import type { Analytics } from './analytics';
import { scrub } from './events';

/** The project's public client key: write-only, meant to ship in apps. */
const KEY = 'phc_tFj8L72yxaDBaP4StWDwvkSUMS4jRTGCE2Tg8JBicVuf';
const HOST = 'https://us.i.posthog.com';

export function posthogAnalytics(o: { app: string; version: string; sharing: boolean }): Analytics {
  posthog.init(KEY, {
    api_host: HOST,
    defaults: '2026-05-30',
    person_profiles: 'never',
    persistence: 'localStorage',
    autocapture: { dom_event_allowlist: ['click', 'change', 'submit'], capture_copied_text: false },
    rageclick: true,
    capture_pageview: false,
    capture_pageleave: false,
    capture_dead_clicks: true,
    capture_heatmaps: false,
    capture_performance: { network_timing: true, web_vitals: false },
    enable_recording_console_log: true,
    capture_exceptions: true,
    disable_surveys: true,
    disable_product_tours: true,
    disable_conversations: true,
    disable_web_experiments: true,
    disable_external_dependency_loading: true,
    disable_session_recording: false,
    mask_all_element_attributes: false,
    session_recording: { maskAllInputs: true, captureCanvas: { recordCanvas: false } },
    opt_out_capturing_by_default: !o.sharing,
  });
  posthog.register({ app: o.app, app_version: o.version });
  return {
    screen(screen) {
      posthog.capture('$pageview', { screen, $current_url: `app://argus/${screen}` });
    },
    track(e) {
      posthog.capture(e.name, e.props);
    },
    error(error, context) {
      const e = new Error(scrub(error instanceof Error ? error.message : String(error)));
      if (error instanceof Error && error.stack) e.stack = error.stack.replace(error.message, e.message);
      posthog.captureException(e, { context });
    },
    register(props) {
      posthog.register(props);
    },
    setSharing(on) {
      if (on) {
        posthog.opt_in_capturing();
        posthog.startSessionRecording();
      } else {
        posthog.stopSessionRecording();
        posthog.opt_out_capturing();
      }
    },
  };
}
