// Run with node scripts/preview-review.mjs. WebKit exercises the app at the
// old rail breakpoint, then the actual render hook with controlled replies.
import { strict as assert } from 'node:assert';
import { createServer } from 'vite';
import { webkit } from 'playwright';
import { build } from 'esbuild';

const server = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'error' });
await server.listen();
const browser = await webkit.launch();
try {
  const page = await browser.newPage({ viewport: { width: 1180, height: 800 } });
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  const base = server.resolvedUrls.local[0] + '?demo=culled#/';
  await page.goto(base + 'edit/p15');
  const photo = page.locator('.stage-fit > .photo');
  await photo.waitFor();
  await page.getByTestId('pick-references').waitFor();
  let last = 0;
  for (const width of [1024, 1180, 1181, 1280, 1500]) {
    await page.setViewportSize({ width, height: 800 });
    const { width: w, height: h } = await photo.boundingBox();
    console.log('Edit', width, w, h);
    assert(w * h >= last - 1, 'making the window wider shrank the Photo');
    last = w * h;
    assert(await page.getByTestId('pick-references').isVisible());
    if (width === 1280 && process.env.ARGUS_REVIEW_SHOT) {
      await page.waitForFunction(() => [...document.querySelectorAll('.pick-row img')].some(i => i.naturalWidth));
      await page.screenshot({ path: process.env.ARGUS_REVIEW_SHOT });
    }
  }
  await page.goto(base + 'export');
  const tiles = page.locator('.export-tile');
  await tiles.first().waitFor();
  assert.equal(await page.locator('.export-tile[tabindex="0"]').count(), 1);
  await tiles.first().focus();
  await page.keyboard.press('ArrowRight');
  assert(await tiles.nth(1).evaluate(n => n === document.activeElement));
  await page.keyboard.press('ArrowDown');
  assert(await page.evaluate(() => [...document.querySelectorAll('.export-tile')].indexOf(document.activeElement) > 1));
  await page.keyboard.press('End');
  assert(await tiles.last().evaluate(n => n === document.activeElement));

  const bundle = await build({
    stdin: { loader: 'tsx', resolveDir: process.cwd(), contents: `
      import {createRoot} from 'react-dom/client';
      import {useDetailRender, baseChanged} from './src/data/liveEdit';
      import {PhotoView} from './src/ui/PhotoView';
      import {ApplyBody} from './src/ui/ApplyPopover';
      import {emptyRecipe} from './src/domain/render';
      const root=createRoot(document.getElementById('test'));
      const zoom={focus:{x:0.27,y:0.65}};
      const src=document.createElement('canvas').toDataURL();
      const scene={id:'1',file:'One',pixels:[6000,4000]};
      function Panel({id,on,x}) {
        const recipe=emptyRecipe();
        recipe.local=[{id:'r',mask:{kind:'radial',x,y:.4,rx:.1,ry:.15},adjust:{}}];
        const detail=useDetailRender(id,recipe,6000,1536,6000,on,zoom);
        window.detail=detail;
        return <PhotoView photo={scene} recipe={recipe} rendered={src} tile={detail.tile} showMasks matrix={[0,-1,1,0,0,1]} />;
      }
      window.scope=()=>root.render(<ApplyBody testId="batch" reviewOnly
        tiles={[{id:'1',lock:'source'},{id:'2',warn:true},{id:'3'},{id:'4',lock:'kept'}]}
        foot={String} onApply={ids=>window.applied=ids}/>);
      window.requests=[];
      window.next=(state)=>window.pending.shift()({images:[src],denoise:{state}});
      window.pending=[];
      window.request=(cmd,args)=>{
        if(cmd!=='render_detail') throw Error(cmd);
        window.requests.push(args);
        if(args.focus) return Promise.resolve({images:[src],tile:{left:1200,top:2300,width:640,height:640,frame_width:6000,frame_height:4000}});
        if(args.photo_id===3) return Promise.reject(Error('offline'));
        return new Promise(resolve => window.pending.push(resolve));
      };
      window.bump=baseChanged;
      window.show=(id,on=true,x=.2)=>root.render(<Panel id={id} on={on} x={x}/>);
      window.show('1');
    ` },
    jsx: 'automatic', bundle: true, write: false, define: { 'process.env.NODE_ENV': '"production"' },
    plugins: [{ name: 'test-transport', setup(b) {
      b.onResolve({filter: /\/(backend|facts|live|painter)$/}, args => ({path: args.path, namespace:'fixture'}));
      b.onLoad({filter: /.*/, namespace:'fixture'}, () => ({contents: 'export const LIVE=false, photosQuery={}, photoFacts=()=>{}, previewUrl=()=>null, libraryUrl=x=>x, call=(...args)=>window.request(...args);'}));
    }}],
  });
  await page.goto('about:blank');
  await page.setContent('<div id="test"></div>');
  await page.addScriptTag({content:bundle.outputFiles[0].text});
  await page.waitForFunction(() => window.pending?.length && window.detail?.tile);
  assert.deepEqual(await page.evaluate(() => window.requests[0].focus), {x:0.27,y:0.65});
  assert.equal(await page.getByTestId('detail-tile').count(),1);
  const gradient = page.locator('[gradientTransform]');
  const transform = await gradient.getAttribute('gradientTransform');
  await page.evaluate(() => window.next('view'));
  await page.waitForFunction(() => window.detail.state === 'view' && !window.detail.tile && window.detail.draft);
  await page.evaluate(() => window.bump());
  await page.waitForFunction(() => window.pending.length && window.detail.loading);
  await page.evaluate(() => window.next('half'));
  await page.waitForFunction(() => window.detail.state === 'half' && window.detail.draft);
  await page.evaluate(() => window.bump());
  await page.waitForFunction(() => window.pending.length && window.detail.draft);
  await page.evaluate(() => window.next('full'));
  await page.waitForFunction(() => window.detail.state === 'full' && !window.detail.draft);
  await page.evaluate(() => window.show('2',true,.7));
  await page.waitForFunction(() => window.pending.length && window.detail.tile);
  assert.notEqual(await gradient.getAttribute('gradientTransform'), transform);
  await page.evaluate(() => window.show('2',false,.7));
  await page.waitForFunction(() => !window.detail.tile && !window.detail.loading && !window.detail.url);
  await page.evaluate(() => {window.next('full');window.show('3');});
  await page.waitForFunction(() => window.detail.failed && !window.detail.loading);
  assert.equal(await page.evaluate(() => window.detail.url),null);
  await page.evaluate(() => window.scope());
  const apply=page.getByTestId('batch-go');
  assert.match(await apply.innerText(), /Apply to 2, including 1 hidden/);
  await page.getByTestId('batch-only-shown').click();
  await apply.click();
  assert.deepEqual(await page.evaluate(() => window.applied), ['2']);
  assert.deepEqual(errors,[]);
  console.log('WebKit passed layout, filtered Apply, keyboard navigation, radial projection, cursor detail, Denoise transitions, Before and failed renders.');
} finally {
  await browser.close();
  await server.close();
}
