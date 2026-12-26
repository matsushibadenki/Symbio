import {intersectionReview} from './intersection-review.js';
import {researchContext,researchPrompt} from './research-context.js';
import {researchBranchName,researchEdit,researchFormula} from './research-proposal.js';
import {openHandwriting} from './handwriting.js';
import {compareDocumentSnapshot, inspectionKey} from './document-state.js';
import {t,setLocale,locale} from './i18n.js';
import {icon} from './icons.js';
import {definitionOf,definitionChanged} from './graph-editor-state.js';
import {parameterMenu, updateParameterInputs} from './surface-parameters.js';
import {playbackBar} from './graph-playback.js';
import {renderSurfaceAxes} from './surface-axes.js';
import {dependencyLayout} from './dependency-layout.js';
import {bindLatexPreview} from './latex-preview.js';
import {createMathKeyboard} from './math-keyboard.js';
import {createDockController} from './dock.js';
import {el} from './dom.js';
import {openSnippetPanel} from './snippet-panel.js';
const api=window.__TAURI__;const view=new URLSearchParams(location.search).get('view')||'preview';
const root=document.getElementById('app');let current=null,layout=null,busy=false,statusKey='ready',detail='',inspection=null,inspectionRequest=null;
const {bindDock, renderTabs, bindSplitter} = createDockController({
  getLayout: () => layout, view, native: Boolean(api), invoke, action, dockCommand, applyLayout,
});
let surface=null,surfaceAxes=null;
let casRuntime=null,casPathDraft=null,allowCasReplay=false;
let graphEditing=null,comparisonTarget=null,reproductionReport=null,reproductionPath=null,mathjsonPath=null,openmathPath=null;
const expandedEditors=new Set(),expandedSections=new Set();let revealCell=null;
let dependencyZoom=view==='dependencies'?1.6:1;
let keyboard=null;const notePreviews=new Set();
let inkPending=false;
const drafts=new Map();let draftQueue=Promise.resolve();
function pendingDrafts(){return inkPending||current?.cells.some(c=>["name","source","source_format","note"].some(k=>drafts.get(c.id)?.[k]!==undefined&&drafts.get(c.id)[k]!==c[k]))||false}
function publishDrafts(){if(api){const pending=pendingDrafts();draftQueue=draftQueue.catch(()=>{}).then(()=>invoke("set_draft",{pending}));}return draftQueue}
async function flushDrafts(){for(const c of [...current.cells]){await commit(c);const note=drafts.get(c.id)?.note;if(note!==undefined&&note!==c.note){await mutate({method:"math.note",id:c.id,text:note});delete drafts.get(c.id).note;}}await publishDrafts();}
function button(key,shape,fn,options={}){return el('button',{type:'button',title:t(key),'aria-label':t(key),onclick:fn,...options},shape?icon(shape):t(key))}
const label=(key,node)=>el('label',{},el('span',{class:'small',text:t(key)}),node);
function field(key,value,attrs={}){return el('input',{'aria-label':t(key),title:t(key),value,...attrs})}
function formula(html){
 const n=el('div',{class:'formula'}),body=el('div',{class:'math-scroll'});body.innerHTML=html; // Only Rust-generated MathML.
 for(const ref of body.querySelectorAll('[data-reference]')){ref.setAttribute('tabindex','0');ref.setAttribute('role','link');ref.setAttribute('aria-label',t('reference_to',{name:ref.dataset.reference}));ref.setAttribute('title',t('reference_to',{name:ref.dataset.reference}));}
 const zoom=button('formula_focus','float',()=>showFormula(html),{class:'formula-zoom'});
 n.append(body,zoom);return n;
}
// Keep a union sign with its interval when a long result wraps. Zoom retains the full expression.
function notebookResultFormula(c){
 const result=formula(c.result_mathml);
 if(c.output.operation!=='isolate_real_roots')return result;
 const body=result.querySelector('.math-scroll'),math=body.firstElementChild;
 const terms=Array.from(math?.firstElementChild?.children??[]);
 if(terms.length<3||terms.length%2!==1||!terms.every((term,i)=>
  i%2===0?term.localName==='mrow':term.localName==='mo'&&term.textContent==='∪'))return result;
 const parts=[];
 for(let i=0;i<terms.length;i+=2){
  const part=math.cloneNode(false);
  if(i>0)part.append(terms[i-1]);
  part.append(terms[i]);
  parts.push(part);
 }
 body.classList.add('root-intervals');
 body.replaceChildren(...parts);
 return result;
}
function showFormula(html){
 const body=el('div',{class:'formula-stage'});body.innerHTML=html;
 const size=el('input',{type:'range',min:22,max:72,value:44,'aria-label':t('formula_size'),oninput:e=>body.style.setProperty('--formula-size',e.target.value+'px')});
 const dialog=el('dialog',{class:'formula-dialog'},el('div',{class:'dialog-head'},el('strong',{text:t('formula_focus')}),size,button('close','close',()=>dialog.close())),body);
 dialog.addEventListener('close',()=>dialog.remove());document.body.append(dialog);dialog.showModal();
}

function showBranchComparison(){
 if(view!=='comparison'){action(()=>invoke('show_comparison'));return;}
 if(!api||current.branches.length<2){root.replaceChildren(el('p',{text:t('comparison_requires_branches')}));return;}
 const baseline=current,body=el('div',{class:'comparison-body'});
 const target=el('select',{'aria-label':t('comparison_target')},...current.branches.filter(b=>b!==current.active).map(b=>el('option',{value:b,text:b})));
 if(current.branches.includes(comparisonTarget)&&comparisonTarget!==current.active)target.value=comparisonTarget;
 const dialog=el('section',{class:'comparison-workspace'},el('div',{class:'dialog-head'},el('strong',{text:t('compare_branches')}),el('span',{text:baseline.active+' →'}),target,button('comparison_help','info',()=>{})),body);
 let serial=0;
 const side=(c)=>{
  if(!c)return el('div',{class:'comparison-side quiet',text:'—'});
  const box=el('div',{class:'comparison-side'},formula(c.mathml));for(const ref of box.querySelectorAll('[data-reference]')){ref.removeAttribute('role');ref.removeAttribute('tabindex');ref.removeAttribute('title');ref.removeAttribute('aria-label');}
  if(c.calculation){const r=c.calculation,params=Object.entries({...r.bindings,...r.exact_bindings}).map(([k,v])=>k+' = '+v).join(', ');box.append(el('div',{class:'small',text:t(r.operation)+(r.variable&&['differentiate','integrate','solve','solve_polynomial','count_real_roots','isolate_real_roots'].includes(r.operation)?' · '+r.variable:'')+(params?' · '+params:'')}));}
  if(c.output?.value!=null&&!c.result_mathml)box.append(el('div',{text:String(c.output.value)}));
  if(c.result_mathml)box.append(el('div',{class:'small',text:t('result')}),formula(c.result_mathml));
  if(c.output)box.append(el('div',{class:'small',text:t(c.output.trust)+' · '+t(c.output.precision)+' · '+c.output.engine}),...c.output.conditions.map(v=>el('div',{class:'small',text:conditionLabel(v)})));
  if(c.calculation_error)box.append(el('div',{class:'calculation-error',text:t(c.calculation_error)}));
  if(c.note)box.append(el('div',{class:'comparison-note',text:c.note}));
  return box;
 };
 const assumption=(a)=>a?(a.domain.interval??t(a.domain))+(a.nonzero?' · '+t('nonzero'):'')+(a.dimension?' · M '+a.dimension[0]+' L '+a.dimension[1]+' T '+a.dimension[2]:''):t('not_configured');
 async function load(){const request=++serial;body.replaceChildren(el('p',{text:t('working')}));try{
  const data=await invoke('compare_branches',{base:baseline.active,target:target.value,generation:baseline.generation,revision:baseline.revision});
  if(request!==serial||!dialog.isConnected||current!==baseline)return;
  const rows=[el('div',{class:'comparison-columns small'},el('strong',{text:data.base}),el('strong',{text:data.target}))];
  for(const a of data.assumptions)rows.push(el('section',{class:'comparison-item'},el('strong',{text:a.symbol+' · '+t('assumptions')}),el('div',{class:'comparison-columns'},el('div',{text:assumption(a.base)}),el('div',{text:assumption(a.target)}))));
  for(const c of data.cells){const item=el('section',{class:'comparison-item'},el('div',{class:'comparison-label'},el('strong',{text:(c.target?.name||c.base?.name)+' · '+t('comparison_'+c.status)}),el('span',{class:'small',text:c.fields.map(f=>t('difference_'+f)).join(' · ')})),el('div',{class:'comparison-columns'},side(c.base),side(c.target)));
   if(c.fields.includes('resolved'))item.append(el('details',{},el('summary',{text:t('resolved_definition')}),el('div',{class:'comparison-columns'},c.base?formula(c.base.resolved_mathml):el('span',{text:'—'}),c.target?formula(c.target.resolved_mathml):el('span',{text:'—'}))));
   if(c.fields.includes('source')){const source=c=>c?el('div',{},el('div',{class:'small',text:t(c.source_format==='latex'?'latex_preview':'expression_format')}),el('pre',{class:'comparison-source',text:c.source})):el('span',{text:'—'});item.append(el('details',{},el('summary',{text:t('source')}),el('div',{class:'comparison-columns'},source(c.base),source(c.target))));}
   rows.push(item);
  }
  if(!data.cells.length&&!data.assumptions.length)rows.push(el('p',{text:t('no_branch_differences')}));
  rows.push(el('div',{class:'small',text:t('unchanged_cells')+' · '+data.unchanged_cells+' · r'+data.revision}));body.replaceChildren(...rows);
 }catch(e){if(request===serial&&dialog.isConnected)body.replaceChildren(el('p',{class:'calculation-error',text:t(e.code||'error')}));}}
 target.addEventListener('change',()=>{comparisonTarget=target.value;load()});root.replaceChildren(dialog);load();
}

async function invoke(name,args){if(current&&name==='surface_command')args={...args,generation:current.generation,revision:current.revision};if(current&&['set_draft','preview_latex','inspect'].includes(name))args={...args,generation:current.generation};return api.core.invoke(name,args)}
function status(key,errorDetail=''){statusKey=key;detail=errorDetail;document.querySelectorAll('.status,.surface-status').forEach(n=>{n.textContent=t(key)+(errorDetail?` ${errorDetail}`:'');n.dataset.error=String(!['ready','working'].includes(key));});}
async function action(fn){if(busy||!api)return;busy=true;document.querySelectorAll('button').forEach(b=>b.disabled=true);status('working');try{await draftQueue;await fn();status('ready')}catch(e){status(e.code||'error',e.detail||e.message||'');if(['revision_conflict','document_changed'].includes(e.code))accept(await invoke('snapshot'));if(['layout_conflict','panel_error','layout_save_failed'].includes(e.code))applyLayout(await invoke('workspace_state'));}finally{busy=false;render();}}
async function mutate(command){const s=await invoke('edit',{generation:current.generation,request:{expected_revision:current.revision,actor:'human',command}});accept(s);return s}
function dockCommand(command){return action(async()=>applyLayout(await invoke('workspace_command',{command,expectedRevision:layout.revision})))}
function accept(s){const decision=compareDocumentSnapshot(current,s);if(decision==='ignore')return;if(current&&decision!=='replace'&&current.active===s.active&&s.cells.length>current.cells.length&&!current.cells.some(c=>c.id===s.selected))expandedEditors.add(`${s.active_document??s.project_id}:${s.active}:editor-${s.selected}`);if(current?.selected!==s.selected||decision==='replace')revealCell=s.selected;if(decision==='replace'){reproductionReport=null;reproductionPath=null;mathjsonPath=null;openmathPath=null;surface=null;surfaceAxes=null;drafts.clear();notePreviews.clear();expandedEditors.clear();graphEditing=null;keyboard=null;inspection=null;inspectionRequest=null;document.querySelectorAll('dialog').forEach(d=>d.close());}current=s;if(view==='surface' && decision==='replace')syncSurfaceForDocument(s.generation);if(statusKey==='unsaved_changes'&&!s.dirty&&!pendingDrafts()){statusKey='ready';detail=''}if(!busy)render();refreshInspection();}
async function fileAction(command) {
 await flushDrafts();
 if (command === 'save' && !current.path) command = 'save_as';
 const snapshot = await invoke(command, {generation: current.generation});
 if (!snapshot) return;
 accept(snapshot);
 if (command === 'open_document' && !snapshot.path) {
  applyLayout(await invoke('reveal_notebook', {generation: snapshot.generation}));
 }
}

function applyLayout(s){if(layout&&s.revision<=layout.revision)return;layout=s;setLocale(s.locale);if(view==='notebook')revealCell=current?.selected;if(!busy)render();}
async function refreshInspection() {
  const key = inspectionKey(current);
  if (!api || view !== 'inspector' || !key || inspection?.key === key || inspectionRequest?.key === key) return;
  const request = {key};
  inspectionRequest = request;
  try {
    const data = await invoke('inspect', {id: current.selected, revision: current.revision});
    if (inspectionRequest !== request || inspectionKey(current) !== key) return;
    inspection = {key, data};
    if (!busy) render();
  } catch (error) {
    if (inspectionRequest === request && inspectionKey(current) === key && error.code !== 'revision_conflict') {
      status(error.code || 'error');
    }
  } finally {
    if (inspectionRequest === request) inspectionRequest = null;
  }
}
function remember(id,part,value){const d=drafts.get(id)||{};d[part]=value;drafts.set(id,d);if(["name","source","source_format","note"].includes(part))publishDrafts()}
function valueFor(c,part){return drafts.get(c.id)?.[part]??c[part]??(part==='source_format'?'expression':undefined)}
async function commit(c){if(definitionChanged(drafts.get(c.id)?.graphBase,c))throw {code:'graph_edit_conflict'};const name=valueFor(c,'name'),source=valueFor(c,'source'),format=valueFor(c,'source_format');if(name!==c.name||source!==c.source||format!==(c.source_format||'expression')){await mutate({method:format==='latex'?'math.define_latex':'math.define',id:c.id,name,source});const d=drafts.get(c.id);if(d){delete d.name;delete d.source;delete d.source_format;delete d.graphBase;}await publishDrafts();}}
function latexPreview(target,onResult,id=null){const host=el('div',{class:'latex-preview','aria-label':t('latex_preview'),role:'status','aria-live':'polite'});if(api)bindLatexPreview(target,host,{request:source=>invoke('preview_latex',{source,id}),translate:t,renderFormula:formula,onResult});return host;}

function header(panel){const tabs=renderTabs(panel);const menu=el('details',{class:'panel-menu'},el('summary',{title:t('dock'),'aria-label':t('dock')},icon('dock')));const target=el('select',{'aria-label':t('dock')},...['objects','notebook','surface','inspector'].filter(p=>p!==panel).map(p=>el('option',{value:p,text:t(p)})));const zone=el('select',{'aria-label':t('dock')},...['center','left','right','top','bottom'].map(p=>el('option',{value:p,text:t(p)})));menu.append(el('div',{},target,zone,button('apply','check',()=>dockCommand({kind:'dock',panel,target:target.value,zone:zone.value})),button('float_group','float',()=>dockCommand({kind:'float_group',panel})),button('return_group','dock',()=>dockCommand({kind:'return_group',panel}))));const floating=layout?.floating.includes(panel);return el('div',{class:'panel-header'},tabs,button(floating?'return_panel':'float',floating?'dock':'float',()=>dockCommand(floating?{kind:'return',panel}:{kind:'dock',panel,target:null,zone:'floating'})),menu)}
function footer(){return el('div',{class:'status','role':'status','aria-live':'polite','data-error':!['ready','working'].includes(statusKey)},el('span',{text:t(statusKey)+(detail?` ${detail}`:'')}),statusKey==='ready'?el('span',{class:'spacer'}):null,statusKey==='ready'?el('span',{class:'quiet',text:`${current?.active||'main'} · r${current?.revision||0}`}):null)}
function documentPicker(){
 if(!current?.documents)return null;
 const picker=el('select',{'aria-label':t('open_documents'),title:t('open_documents'),onchange:e=>action(async()=>{await flushDrafts();accept(await invoke('switch_document',{generation:current.generation,id:Number(e.target.value)}))})},...current.documents.map(d=>el('option',{value:d.id,title:d.path||t('untitled'),text:`${d.id} · ${d.name}${d.dirty?' ●':!d.path?' ○':''}`})));
 picker.value=current.active_document;
 return el('div',{class:'document-picker'},icon('documents'),picker,button('close_document','close',()=>action(()=>fileAction('close_document'))));
}
function toolbar(){const title=field('name',current?.name||'Symbio',{class:'title-input',onchange:e=>action(()=>mutate({method:'math.rename',name:e.target.value}))});const languages=el('select',{'aria-label':t('locale'),onchange:e=>dockCommand({kind:'locale',locale:e.target.value})},el('option',{value:'en',text:'EN'}),el('option',{value:'ja',text:'日本語'}),el('option',{value:'zh-CN',text:'简体中文'}));languages.value=locale;return el('div',{class:'toolbar'},el('div',{class:'brand'},el('span',{class:'brand-mark',text:'∿'}),'Symbio'),title,documentPicker(),el('span',{class:'spacer'}),view==='preview'?el('span',{class:'preview-banner',text:t('preview')}):null,button('undo','undo',()=>action(()=>mutate({method:'math.undo'})),current?.can_undo?{}:{disabled:''}),button('redo','redo',()=>action(()=>mutate({method:'math.redo'})),current?.can_redo?{}:{disabled:''}),el('span',{class:'separator'}),button('new_document','new',()=>action(()=>fileAction('new_document'))),button('open_document','open',()=>action(()=>fileAction('open_document'))),button('save','save',()=>action(()=>fileAction('save'))),button('save_as','saveAs',()=>action(()=>fileAction('save_as'))),button(current?.recovery_failed?'recovery_failed':'recovery','history',()=>action(()=>invoke('show_recovery',{onlyIfAvailable:false})),current?.recovery_failed?{class:'recovery-warning'}:{}),el('span',{class:'small toolbar-status',role:'status',title:detail||current?.path||t('untitled'),text:['ready','working'].includes(statusKey)?t(current?.dirty||!current?.path?'unsaved':'saved'):t(statusKey)}),button('export','json',showJson),button('reset_layout','reset',()=>dockCommand({kind:'reset'})),languages)}
function addFormula(){
 return action(()=>{
  const names=new Set(current.cells.map(c=>c.name));
  let suffix=Math.max(0,...current.cells.map(c=>c.id))+1;
  while(names.has(`e${suffix}`))suffix++;
  return mutate({method:'math.define_latex',id:null,name:`e${suffix}`,source:'x^{2}'});
 });
}
function showSnippets(){
 const {generation,active}=current;
 openSnippetPanel({
  translate:t,
  preview:source=>invoke('preview_latex',{source}),
  insert:async({id,source})=>{
   if(current.generation!==generation||current.active!==active)throw {code:'document_changed'};
   if(busy)throw {code:'panel_busy'};
   const names=new Set(current.cells.map(cell=>cell.name));
   let name=id;
   for(let suffix=2;names.has(name);suffix++)name=id+'_'+suffix;
   const snapshot=await mutate({method:'math.define_latex',id:null,name,source});
   return snapshot.selected;
  },
  onInserted:id=>root.querySelector('[data-focus="source-'+id+'"]')?.focus(),
 });
}
function objects(){
 const out=el('div',{class:'content side-content'},el('div',{class:'section-title'},el('h2',{text:t('expressions')}),button('add','add',addFormula)));
 out.append(el('ul',{class:'object-list'},...current.cells.map(c=>{const preview=el('div',{class:'object-formula'});preview.innerHTML=c.mathml;const parameters=c.parameters??c.symbols;const signature=c.dependent_symbol?`${parameters.join(', ')||'—'} → ${c.dependent_symbol}`:parameters.length?parameters.join(', '):c.dependencies?.length?`${t('references')} · ${c.dependencies.length}`:t('constant_expression');return el('li',{},el('button',{class:'object-row','aria-pressed':current.selected===c.id,onclick:()=>action(()=>selectCell(c.id))},el('span',{class:'symbol',text:c.name}),el('span',{class:'object-meta'},el('span',{text:signature}),preview)))})));
 out.append(el('div',{class:'section-title'},el('h2',{text:t('assumptions')}),button('unassigned_domain_help','info',()=>{})));
 const symbols=[...new Set([...Object.keys(current.assumptions),...current.cells.flatMap(c=>c.parameters??c.symbols)])].sort();for(const symbol of symbols)out.append(assumptionForm(symbol,current.assumptions[symbol]??{domain:'unspecified',nonzero:false,dimension:null},!current.assumptions[symbol]));
 const symbol=field('symbol','',{placeholder:'x',maxlength:48});out.append(el('form',{class:'branch-row',onsubmit:e=>{e.preventDefault();action(()=>mutate({method:'math.assume',symbol:symbol.value,assumption:{domain:'unspecified',nonzero:false,dimension:null}}))}},symbol,button('add','add',()=>symbol.form.requestSubmit())));
 out.append(el('div',{class:'section-title'},el('h2',{text:t('branch')}),icon('branch')));
 const branches=el('select',{'aria-label':t('branch'),onchange:e=>action(()=>mutate({method:'math.checkout',name:e.target.value}))},...current.branches.map(b=>el('option',{value:b,text:b})));branches.value=current.active;out.append(el('div',{class:'branch-row'},branches,button('compare_branches','branch',showBranchComparison,current.branches.length<2||!api?{disabled:''}:{})));
 const branch=field('new_branch','',{placeholder:t('new_branch'),maxlength:64});out.append(el('form',{class:'branch-row',onsubmit:e=>{e.preventDefault();action(()=>mutate({method:'math.branch',name:branch.value}))}},branch,button('create_branch','branch',()=>branch.form.requestSubmit())));
 return out;
}
function assumptionForm(symbol,a,inferred=false){
 const domains=el('select',{'aria-label':`${symbol} · ${t('assumptions')}`},...['unspecified','real','nonnegative','positive','nonpositive','negative','interval','complex'].map(d=>el('option',{value:d,text:t(d==='interval'?'interval_domain':d)})));
 domains.value=a.domain.interval?'interval':a.domain;
 const bounds=field('interval_bounds',a.domain.interval??'',{placeholder:'[1/3, inf)',maxlength:520,dir:'ltr'});
 function updateBounds(){bounds.hidden=domains.value!=='interval';bounds.required=!bounds.hidden;bounds.setCustomValidity('');}
 updateBounds();
 domains.addEventListener('change',updateBounds);
 bounds.addEventListener('input',()=>bounds.setCustomValidity(''));
 const nonzero=el('input',{type:'checkbox',checked:a.nonzero});
 const dimensions=[0,1,2].map(i=>field('dimension',a.dimension?.[i]??'',{type:'number',min:-16,max:16,placeholder:['M','L','T'][i]}));
 const form=el('form',{class:'assumption',title:inferred?t('unassigned_domain_help'):'',onsubmit:async event=>{
  event.preventDefault();
  const baseline=current;
  const dimension=dimensions.every(d=>d.value==='')?null:dimensions.map(d=>Number(d.value));
  const assumption={domain:domains.value,nonzero:nonzero.checked,dimension};
  if(domains.value==='interval'){
   const text=bounds.value;
   try{assumption.domain={interval:await invoke('canonical_interval',{text})};}
   catch{if(form.isConnected && bounds.value===text){bounds.setCustomValidity(t('invalid_interval'));bounds.reportValidity();}return;}
   if(!form.isConnected || current!==baseline || domains.value!=='interval' || bounds.value!==text)return;
  }
  action(()=>mutate({method:'math.assume',symbol,assumption}));
 }},el('div',{class:'assumption-top'},el('span',{class:'symbol',text:symbol}),domains,button('apply','check',()=>form.requestSubmit())),bounds,el('label',{},nonzero,t('nonzero')),el('div',{class:'dimension',title:t('dimension')},...dimensions));
 return form;
}
function sectionKey(name){return `${current.active_document??current.project_id}:${current.active}:${name}`}
function disclosure(name,title,...children){const key=sectionKey(name);const details=el('details',{class:'inspector-disclosure',...(expandedSections.has(key)?{open:''}:{})},el('summary',{},title),...children);details.addEventListener('toggle',()=>{if(details.open)expandedSections.add(key);else expandedSections.delete(key)});return details;}
async function selectCell(id){await mutate({method:'math.select',id});revealCell=id;if(['objects','inspector','dependencies'].includes(view)&&layout)applyLayout(await invoke('reveal_notebook',{generation:current.generation}));}
async function editHandwriting(cell) {
 const {generation,revision}=current;
 if(cell&&pendingDrafts())throw {code:'draft_pending'};
 const initialInk=cell?await invoke('handwriting_cell_ink',{id:cell.id,generation,revision}):null;
 const initialSource=cell?.source_format==='expression'
  ?await invoke('convert_source',{source:cell.source,fromFormat:'expression',toFormat:'latex'})
  :cell?.source;
 const workspaceValid=()=>current.generation===generation&&(!cell||current.revision===revision);
 if(!workspaceValid())throw {code:'revision_conflict'};
 await openHandwriting({translate:t,generationValid:workspaceValid,initialInk,initialSource,
 readSettings:()=>invoke('handwriting_settings'),
 pickPath:kind=>invoke('handwriting_pick_path',{kind,generation}),
 configure:(models,runtime)=>invoke('configure',{models,runtime,generation}),
 updateInk:(ink,revision)=>invoke('ink_update',{ink,revision,generation}),
 recognize:revision=>invoke('recognize',{revision,generation}),
 cancelRecognition:revision=>invoke('handwriting_cancel',{revision,generation}),
 preview:source=>invoke('preview_latex',{source,generation}),
 pending:value=>{inkPending=value;publishDrafts()},
 commit:async(source,ink)=>{
  if(!cell)await flushDrafts();
  if(!workspaceValid())throw {code:'revision_conflict'};
  let i=1;while(current.cells.some(c=>c.name==='ink'+i))i++;
  const command={id:cell?.id??null,name:cell?.name??'ink'+i,source};
  if(cell||ink.strokes.length)await mutate({method:'math.define_handwritten',...command,ink:ink.strokes.length?ink:null});
  else await mutate({method:'math.define_latex',...command});
 }
 });
}
function researchReview(proposal, baseline, dialog, isCurrent = () => true) {
 const message=el('p',{'aria-live':'polite',class:'small',text:t('research_formula_only')});
 const assumptions=Object.entries(proposal.assumptions);
 const branch=assumptions.length?researchBranchName(baseline.branches):null;
 const buttons=[];
 async function approve(targetBranch){
  const edit=researchEdit(proposal,baseline,current,targetBranch);
  if(!edit){message.textContent=t('research_stale');return;}
  if(pendingDrafts()){message.textContent=t('draft_pending');return;}
  for(const control of buttons)control.disabled=true;
  try {
   await draftQueue;
   if(!dialog.open || !isCurrent())return;
   accept(await invoke('edit',edit));
   dialog.close();
  } catch(error) {
   message.textContent=t(error.code||'error');
  } finally {
   for(const control of buttons)control.disabled=false;
  }
 }
 buttons.push(button('research_approve',null,()=>approve(null),branch?{}:{class:'primary'}));
 if(branch)buttons.push(button(proposal.solveFor?'research_approve_solution_branch':'research_approve_branch',null,()=>approve(branch),{class:'primary'}));
 return el('section',{class:'research-review'},
  el('strong',{text:t('research_proposed_formula')}),
  formula(proposal.mathml),
  assumptions.length?el('div',{},
   el('strong',{text:t('research_scratch_assumptions')}),
   el('ul',{},...assumptions.map(([symbol,value])=>el('li',{text:
    conditionLabel(symbol+': '+(value.domain.interval?'∈ '+value.domain.interval:value.domain)+(value.nonzero?', nonzero':''))+
    (value.dimension?' · M '+value.dimension[0]+' L '+value.dimension[1]+' T '+value.dimension[2]:'')})))):null,
  message,
  branch?el('p',{class:'small',text:t('research_branch_scope',{branch})}):null,
  el('div',{class:'research-actions'},...buttons));
}

function researchContextPicker(snapshot) {
 const cells=new Set(),assumptions=new Set();
 const preview=el('pre',{class:'research-context-preview',hidden:''});
 const select=(value,label,selection)=>el('label',{},el('input',{type:'checkbox',onchange:event=>{
  if(event.target.checked)selection.add(value);else selection.delete(value);
  preview.textContent=researchContext(snapshot,cells,assumptions);
  preview.hidden=!preview.textContent;
 }}),el('span',{text:label}));
 const groups=[
  [t('expressions'),snapshot.cells.map(cell=>select(cell.id,cell.name,cells))],
  [t('assumptions'),Object.keys(snapshot.assumptions).map(name=>select(name,name,assumptions))],
 ];
 const control=el('details',{class:'research-context'},
  el('summary',{text:t('research_context')}),
  el('p',{class:'small',text:t('research_context_help')}),
  ...groups.filter(([,items])=>items.length).map(([name,items])=>
   el('fieldset',{},el('legend',{text:name}),...items)),
  preview);
 return {control,selected:()=>researchContext(snapshot,cells,assumptions)};
}

let activeResearch = null;
function showResearch() {
 const provider = el('select', {'aria-label': t('research_provider')},
  ...[['local',t('research_local')],['openai','OpenAI'],['gemini','Google Gemini']]
   .map(([value,text])=>el('option',{value,text})));
 const model = field('research_model','',{required:'',maxlength:200});
 const localBase = field('research_url','http://127.0.0.1:11434/v1');
 const apiKey = field('research_key','',{type:'password',autocomplete:'off'});
 const prompt = el('textarea',{'aria-label':t('research_prompt'),placeholder:t('research_prompt'),required:'',maxlength:32768});
 const response = el('div',{'aria-live':'polite'});
 const urlLabel = label('research_url',localBase);
 provider.addEventListener('change',()=>{
  urlLabel.hidden=provider.value!=='local';
  intersections.hidden=provider.value!=='local';
  apiKey.value='';
 });
 const dialog = el('dialog',{class:'research-dialog','aria-label':t('research')});
 const submit = el('button',{type:'submit',text:t('research_send')});
 const intersections=el('button',{type:'submit',title:t('research_intersections_help'),text:t('research_intersections')});
 const contextSnapshot=current;
 const context=researchContextPicker(contextSnapshot);
 const selected = current.cells.find(c=>c.id===current.selected);
 const form = el('form',{class:'research-form'},
  el('div',{class:'research-settings'},label('research_provider',provider),label('research_model',model),urlLabel,label('research_key',apiKey)),
  prompt,context.control,
  el('div',{class:'research-actions'},selected?button('research_insert','add',()=>{
   prompt.value += (prompt.value?'\n\n':'')+selected.name+' ['+selected.source_format+']\n'+selected.source;
   prompt.focus();
  }):null,submit,intersections));
 let request=null;
 const cancel=button('research_cancel',null,cancelRequest,{hidden:''});
 function setRunning(running){
  for(const field of form.elements)field.disabled=running;
  cancel.hidden=!running;
  cancel.disabled=false;
 }
 async function cancelRequest(){
  const pending=request;
  if(!pending||pending.cancelled)return;
  pending.cancelled=true;
  cancel.disabled=true;
  try {
   await invoke('cancel_research',{requestId:pending.id});
   response.replaceChildren(el('p',{text:t('research_cancelled')}));
  } catch(error) {
   response.replaceChildren(el('p',{class:'calculation-error',text:t(error.code||String(error))}));
  } finally {
   if(activeResearch===pending)activeResearch=null;
   request=null;
   setRunning(false);
  }
 }
 form.addEventListener('submit',async event=>{
  event.preventDefault();
  if(activeResearch){response.replaceChildren(el('p',{text:t('research_busy')}));return;}
  const baseline=current;
  const payload=context.selected();
  if(payload&&(baseline.generation!==contextSnapshot.generation||baseline.revision!==contextSnapshot.revision)){
   response.replaceChildren(el('p',{class:'calculation-error',text:t('research_context_stale')}));
   return;
  }
  const question=researchPrompt(prompt.value,payload);
  if(!prompt.value.trim()||new TextEncoder().encode(question).length>32768){
   response.replaceChildren(el('p',{class:'calculation-error',text:t('invalid_research_prompt')}));
   return;
  }
  const pending={id:crypto.getRandomValues(new Uint32Array(4)).join('-'),cancelled:false};
  request=pending;
  activeResearch=pending;
  setRunning(true);
  response.replaceChildren(el('p',{text:t('working')}));
  try {
   const report=await invoke('run_research',{intersections:event.submitter===intersections,requestId:pending.id,provider:provider.value,model:model.value.trim(),prompt:question,
    localBase:provider.value==='local'?localBase.value.trim():null,apiKey:apiKey.value||null});
   if(pending.cancelled||!dialog.isConnected)return;
   const evidence=report.evidence.map(({tool,arguments:args,result})=>{
    const cell=result.cell;
    const resultText=cell?.result_text||result.preview?.expression||t(cell?.calculation_error||result.error?.code||'no_result');
    const proposal=researchFormula(tool,args,result);
    if(tool==='math_intersections'){
     return intersectionReview({tool, arguments:args, result}, {
      t,
      calculate:draft=>invoke('review_intersections',{draft}),
      approval:(proposal,isCurrent)=>researchReview(proposal,baseline,dialog,isCurrent),
     });
    }
    return el('details',{},el('summary',{text:tool+' · '+resultText}),
     proposal?researchReview(proposal,baseline,dialog):null,
     el('details',{},el('summary',{text:t('json')}),el('pre',{text:JSON.stringify({arguments:args,result},null,2)})));
   });
   response.replaceChildren(...(report.answer?[el('h3',{text:t('research_answer')}),
    el('div',{class:'research-answer',text:report.answer})]:[]),
    el('h3',{text:t('research_evidence')}),...evidence,
    ...(evidence.length?[]:[el('p',{class:'small',text:t('research_no_evidence')})]));
   if(event.submitter===intersections)response.scrollIntoView({block:'nearest'});
  } catch(error) {
   if(pending.cancelled||!dialog.isConnected)return;
   const [key,code]=String(error?.code||error).split(':');
   response.replaceChildren(el('p',{class:'calculation-error',text:t(key)+(code?' ('+code+')':'')}));
  } finally {
   if(!pending.cancelled){
    if(activeResearch===pending)activeResearch=null;
    request=null;
    setRunning(false);
   }
  }
 });
 dialog.append(el('div',{class:'dialog-head'},el('strong',{text:t('research')}),
  button('research_help','info',()=>{}),cancel,button('close','close',()=>dialog.close())),form,response);
 dialog.addEventListener('close',()=>{void cancelRequest();apiKey.value='';dialog.remove()});
 document.body.append(dialog);
 dialog.showModal();
}
function notebook(){
 const out=el('div',{class:'content notebook'});
 if(api){
  const add=el('button',{type:'button',class:'notebook-add',onclick:addFormula},icon('add'),t('add'));
  const tools=el('div',{class:'notebook-tools'},
   current.cells.length?add:null,
   el('button',{type:'button',class:'notebook-snippets',title:t('snippets_open'),'aria-haspopup':'dialog',onclick:showSnippets},icon('snippets'),t('snippets')),
   el('span',{class:'spacer'}),
   button('research','research',showResearch),
   button('handwriting','handwriting',()=>action(()=>editHandwriting())));
  out.append(tools);
  if(!current.cells.length)out.append(el('div',{class:'notebook-empty'},add));
 }else if(!current.cells.length)out.append(el('div',{class:'empty',text:t('empty')}));
 for(const c of current.cells)out.append(cell(c));
 return out;
}
function toggleKeyboard(c,kind,target){
 const start=target.selectionStart,end=target.selectionEnd;
 keyboard=keyboard?.id===c.id&&keyboard.kind===kind?null:{id:c.id,kind};render();
 const next=root.querySelector(`[data-focus="${kind}-${c.id}"]`);if(next){next.focus();next.setSelectionRange(start,end)}
}
function keyboardButton(c,kind,target){return button(kind==='note'?'keyboard_latex':'math_keyboard','keyboard',()=>toggleKeyboard(c,kind,target),{'aria-expanded':keyboard?.id===c.id&&keyboard.kind===kind,onpointerdown:e=>e.preventDefault()})}
function cell(c){
 const editorKey=sectionKey(`editor-${c.id}`),selected=current.selected===c.id;
 const draftChanged=['name','source','source_format'].some(k=>valueFor(c,k)!==(c[k]??(k==='source_format'?'expression':undefined)));
 const editing=expandedEditors.has(editorKey)||draftChanged||(keyboard?.id===c.id&&keyboard.kind==='source');
 const finishEdit=()=>{expandedEditors.delete(editorKey);keyboard=null;};
 const discardSource=()=>action(async()=>{const d=drafts.get(c.id);if(d)for(const key of ['name','source','source_format','graphBase'])delete d[key];finishEdit();await publishDrafts();});
 const name=field('name',valueFor(c,'name'),{class:'cell-name',maxlength:48,'data-focus':`name-${c.id}`,oninput:e=>remember(c.id,'name',e.target.value)});
 const source=el('textarea',{'aria-label':`${t('source')} ${c.id}`,class:'cell-source',spellcheck:'false',autocorrect:'off',autocapitalize:'off',rows:2,maxlength:2048,'data-focus':`source-${c.id}`,oninput:e=>{remember(c.id,'source',e.target.value);refreshDraft()}});source.value=valueFor(c,'source');
 const format=valueFor(c,'source_format');
 const sourceFormat=el('select',{'aria-label':t('source_format'),title:t('source_format'),onchange:e=>{const target=e.target.value;action(async()=>{const converted=await invoke('convert_source',{source:valueFor(c,'source'),fromFormat:format,toFormat:target});remember(c.id,'source',converted);remember(c.id,'source_format',target);await publishDrafts()})}},el('option',{value:'expression',text:t('expression_format')}),el('option',{value:'latex',text:'LaTeX'}));sourceFormat.value=format;
 const segLabel=el('span',{class:'small'});
 function refreshDraft(){const changed=valueFor(c,'source')!==c.source||format!==(c.source_format||'expression');form.dataset.draft=String(changed);segLabel.textContent=changed?t('draft_preview'):t('source_saved');}
 let inputSymbols=c.parameters??c.symbols??[];
 const exactValues={...(c.calculation?.exact_bindings||{}),...(drafts.get(c.id)?.exactBindings||{})};
 const bindingValues={...(c.calculation?.operation==='evaluate'?c.calculation.bindings:{}),...(drafts.get(c.id)?.numericBindings||{})};
 const variable=field('variable',drafts.get(c.id)?.variable??c.calculation?.variable??'x',{class:'variable',spellcheck:'false',autocorrect:'off',autocapitalize:'off',oninput:e=>{remember(c.id,'variable',e.target.value);updateOperationLabels()}});
 const widthDraftKey='rootWidth:'+current.active;
 const widthInput=field('root_max_width',drafts.get(c.id)?.[widthDraftKey]??c.calculation?.max_width??'',{
  class:'isolation-width',type:'text',placeholder:'1',maxlength:120,spellcheck:'false',
  'data-focus':`root-width-${c.id}`,title:t('root_width_help'),
  oninput:e=>remember(c.id,widthDraftKey,e.target.value),
  onkeydown:e=>{if(e.key==='Enter'){e.preventDefault();run('isolate_real_roots');}}
 });
 const run=operation=>action(async()=>{
  if(operation==='substitute'){
   const values=Object.fromEntries([...exactInputs.querySelectorAll('input')].filter(n=>n.value.trim()).map(n=>[n.dataset.symbol,n.value.trim()]));
   if(!Object.keys(values).length)throw {code:'exact_bindings_required'};
   await commit(c);await mutate({method:'math.substitute',id:c.id,values});finishEdit();return;
  }
  const command={method:'math.transform',id:c.id,operation,variable:variable.value,bindings:{}};
  if(operation==='isolate_real_roots' && widthInput.value.trim()){
   const width=widthInput.value.trim();
   if(!/^(?:[0-9]+(?:\/[0-9]+|\.[0-9]*)?|\.[0-9]+)$/.test(width)||!width.split('/').every(part=>/[1-9]/.test(part))){
    widthInput.focus();throw {code:'invalid_root_width'};
   }
   command.max_width=width;
  }
  if(operation==='evaluate'){
   for(const input of numericInputs.querySelectorAll('input')){
    if(input.value.trim()===''||!input.validity.valid||!Number.isFinite(input.valueAsNumber))throw {code:'numeric_bindings_required'};
    command.bindings[input.dataset.symbol]=input.valueAsNumber;
   }
  }
  await commit(c);await mutate(command);
  if(operation==='isolate_real_roots' && drafts.has(c.id))delete drafts.get(c.id)[widthDraftKey];
  finishEdit();
 });
 const contextual=el('span',{class:'context-operations'});let cellKind=c.kind||'scalar';
 function updateKind(result){const kind=result.kind||c.kind||'scalar';cellKind=kind;if(contextual.parentElement)contextual.parentElement.dataset.kind=kind;contextual.replaceChildren();
  const operations=kind==='matrix'?{determinant:'det',inverse:'A⁻¹',transpose:'Aᵀ'}:kind==='equation'?{solve:'x = ?',count_real_roots:t('count_real_roots'),isolate_real_roots:t('isolate_real_roots'),solve_polynomial:'x = ? · CAS'}:{};
  for(const [operation,glyph]of Object.entries(operations)){
   const control=el('button',{type:'button',title:t(operation),'aria-label':`${t(operation)} ${c.id}`,'data-operation':operation,onclick:()=>run(operation),...(operation==='solve_polynomial'&&!casRuntime?.python?{disabled:'',title:t('cas_unavailable')}: {})},glyph);
   if(operation==='isolate_real_roots'){
    contextual.append(el('span',{class:'isolation-controls'},label('root_max_width',widthInput),control));
   }else contextual.append(control);
  }
 }
 updateKind({kind:c.kind});
 const secondary=el('div',{class:'operation-bar secondary-operations'},
  ...Object.entries({differentiate:'d/dx',integrate:'∫',expand:'( )',factor:'(·)(·)'}).map(([key,glyph])=>
   el('button',{type:'button',title:t(key),'data-operation':key,'aria-label':`${t(key)} ${c.id}`,onclick:()=>run(key)},glyph)),
  button('surface_show','surface',()=>action(async()=>{await commit(c);surface=await invoke('surface_command',{command:{kind:'select',id:c.id,mode:'surface'}})})),
  button('plot','plot',()=>action(async()=>{await commit(c);surface=await invoke('surface_command',{command:{kind:'select',id:c.id,mode:'curve'}})}),{'data-operation':'plot'}));
 const more=disclosure(`cell-operations-${c.id}`,el('span',{text:t('more_operations')}),secondary);
 more.className='cell-more-operations';
 const ops=el('div',{class:'operation-bar'},
  el('button',{type:'button',class:'primary',title:t('compute_help'),'aria-label':`${t('compute')} ${c.id}`,onclick:()=>run('compute')},t('compute')),
  contextual,label('variable',variable),
  el('button',{type:'button','data-operation':'substitute',title:t('substitute_help'),'aria-label':`${t('substitute')} ${c.id}`,onclick:()=>{exactSettings.open=true;exactInputs.querySelector('input')?.focus()}},t('substitute')),
  el('button',{type:'button','data-operation':'evaluate',title:t('evaluate'),'aria-label':`${t('evaluate')} ${c.id}`,onclick:()=>{numericSettings.open=true;numericInputs.querySelector('input')?.focus()}},'≈ '+t('numeric_short')));
 ops.dataset.kind=cellKind;
 const factorControl=secondary.querySelector('[data-operation="factor"]');
 if(!casRuntime?.python){factorControl.disabled=true;factorControl.title=t('cas_unavailable');}
 const numericInputs=el('div',{class:'numeric-inputs'});
 const numericSettings=el('details',{class:'numeric-settings'},el('summary',{},icon('settings'),el('span',{text:t('numeric_parameters')})),numericInputs,el('button',{type:'button',class:'outline',title:t('evaluate'),'aria-label':`${t('evaluate')} ${c.id}`,onclick:()=>run('evaluate')},'≈',el('span',{class:'word',text:t('evaluate')})));
 function refreshNumericBindings(){numericInputs.replaceChildren(...inputSymbols.map(symbol=>el('label',{class:'numeric-binding'},el('span',{text:symbol}),el('input',{type:'number',step:'any','aria-required':'true',value:bindingValues[symbol]??'','data-symbol':symbol,'aria-label':`${t('numeric_value')} ${symbol}`,oninput:e=>{bindingValues[symbol]=e.target.value;remember(c.id,'numericBindings',{...bindingValues})}}))));if(!inputSymbols.length)numericInputs.append(el('span',{class:'small',text:t('no_numeric_parameters')}));}
 refreshNumericBindings();
 const exactInputs=el('div',{class:'numeric-inputs'});
 const exactSettings=el('details',{class:'numeric-settings exact-settings'},el('summary',{},icon('settings'),el('span',{text:t('exact_parameters')})),exactInputs,button('exact_values_help','info',()=>{}),el('button',{type:'button',class:'outline',title:t('substitute'),'aria-label':`${t('apply_substitution')} ${c.id}`,onclick:()=>run('substitute')},t('apply_substitution')));
 function refreshExactBindings(){exactInputs.replaceChildren(...inputSymbols.map(symbol=>el('label',{class:'numeric-binding'},el('span',{text:symbol}),el('input',{type:'text',value:exactValues[symbol]??'',placeholder:'2, 1/3','data-symbol':symbol,'aria-label':`${t('exact_value')} ${symbol}`,spellcheck:'false',autocorrect:'off',autocapitalize:'off',oninput:e=>{exactValues[symbol]=e.target.value;remember(c.id,'exactBindings',{...exactValues})}}))));if(!inputSymbols.length)exactInputs.append(el('span',{class:'small',text:t('no_numeric_parameters')}));}
 refreshExactBindings();
 const form=el('form',{class:'input-form notebook-cell-body',novalidate:'','data-editing':editing,onsubmit:e=>{e.preventDefault();action(async()=>{await commit(c);finishEdit()})}},el('div',{class:'authored-formula equation-row'},el('span',{class:'equation-label',text:t('definition')}),formula(c.definition_mathml||c.mathml)));
 if(editing){
  const preview=el('div',{class:'latex-preview input-render'});
  if(api)bindLatexPreview(source,preview,{request:async text=>{const latex=format==='latex'?text:await invoke('convert_source',{source:text,fromFormat:'expression',toFormat:'latex'});return invoke('preview_latex',{source:latex,id:c.id})},translate:t,renderFormula:formula,onResult:result=>{inputSymbols=result.parameters??result.symbols??inputSymbols;updateKind(result);updateOperationLabels();refreshNumericBindings();refreshExactBindings()}});
  else preview.append(formula(c.mathml));
  form.append(el('div',{class:'source-editor'},source,el('div',{class:'cell-top'},button('apply','check',()=>form.requestSubmit()),button('discard_edit','undo',discardSource),keyboardButton(c,'source',source),sourceFormat,button('latex_help','info',()=>source.focus()),button('reference_help','branch',()=>source.focus()),segLabel),preview));
  if(keyboard?.id===c.id&&keyboard.kind==='source')form.querySelector('.source-editor').append(createMathKeyboard(source,{id:`${current.active}:${c.id}`,mode:format,onRun:run,onClose:()=>{keyboard=null;render()}}));
 }
 function updateOperationLabels(){const symbol=variable.value.trim()||'x';for(const [key,text]of Object.entries({differentiate:`${inputSymbols.some(s=>s!==symbol)?'∂/∂':'d/d'}${symbol}`,integrate:`∫ d${symbol}`,solve:`${symbol} = ?`,solve_polynomial:`${symbol} = ? · CAS`})) {const control=contextual.querySelector(`[data-operation="${key}"]`)||secondary.querySelector(`[data-operation="${key}"]`);if(control)control.textContent=text;}}
 updateOperationLabels();


 if(c.calculation_error){form.append(el('div',{class:'calculation-error',role:'alert'},el('strong',{text:t('recalculation_failed')}),el('span',{text:t(c.calculation_error)})));}
 if(c.output){
  const conditions=c.output.conditions.map(condition=>el('li',{text:conditionLabel(condition)}));
  const precision=c.output.precision==='exact'?t('exact'):c.output.precision==='float64; no certified error bound'?t('float64'):c.output.precision;
  const revision=c.calculated_revision==null?null:el('span',{
   class:'result-revision',title:`${t('recalculated')} · r${c.calculated_revision}`,
   'aria-label':`${t('recalculated')} · r${c.calculated_revision}`,text:`r${c.calculated_revision}`});
  const heading=el('div',{class:'output-header'},
   el('strong',{class:'result-operation',text:t(c.output.operation)}),
   el('div',{class:'result-evidence'},el('span',{text:precision}),
    el('span',{class:`trust-badge ${c.output.trust}`,text:t(c.output.trust)}),revision));
  form.append(el('div',{class:'output'},heading,
   el('div',{class:'equation-row'},el('span',{class:'equation-label',text:t('result')}),
    c.result_mathml?notebookResultFormula(c):el('div',{class:'numeric',text:c.result_text})),
   conditions.length?el('div',{class:'result-conditions'},el('strong',{text:t('conditions')}),el('ul',{},...conditions)):null));
 }else if(!c.calculation_error&&selected)form.append(el('div',{class:'small no-result',text:t('no_result')}));
 form.append(ops,exactSettings,numericSettings,more);
 if(c.dependencies?.length){const links=el('div',{class:'cell-dependencies'},el('span',{class:'small',text:t('references')}));for(const id of c.dependencies){const dependency=current.cells.find(c=>c.id===id);links.append(el('button',{type:'button',class:'reference-chip',onclick:()=>action(()=>selectCell(id)),text:dependency.name}));}form.append(links);form.append(el('details',{class:'resolved-definition'},el('summary',{text:t('resolved_definition')}),formula(c.resolved_mathml)));}

 const note=el('textarea',{'aria-label':`${t('note')} ${c.id}`,rows:2,maxlength:4096,'data-focus':`note-${c.id}`,oninput:e=>remember(c.id,'note',e.target.value)});note.value=valueFor(c,'note');
 const noteKey=`${current.active}:${c.id}`;
 const showNotePreview=notePreviews.has(noteKey)||(keyboard?.id===c.id&&keyboard.kind==='note');
 const noteTools=el('div',{class:'note-tools'},keyboardButton(c,'note',note),button('latex_preview','plot',()=>{if(notePreviews.has(noteKey))notePreviews.delete(noteKey);else notePreviews.add(noteKey);render()},{'aria-pressed':showNotePreview}),button('note_to_seg','add',()=>action(async()=>{
  await invoke('preview_latex',{source:note.value});
  let n=current.cells.length+1;while(current.cells.some(cell=>cell.name===`latex${n}`))n++;
  await mutate({method:'math.define_latex',id:null,name:`latex${n}`,source:note.value});
 })),button('keyboard_note_help','info',()=>note.focus()));
 const noteKeyboard=keyboard?.id===c.id&&keyboard.kind==='note'?createMathKeyboard(note,{id:noteKey,mode:'latex',includeReference:true,onClose:()=>{keyboard=null;render()}}):null;
 const noteDisclosureKey=sectionKey(`note-${c.id}`);const noteSection=el('details',{class:'cell-note',...((showNotePreview||expandedSections.has(noteDisclosureKey))?{open:''}:{})},el('summary',{text:t('note')}),noteTools,note,showNotePreview?latexPreview(note):null,noteKeyboard,button('save_note','check',()=>action(async()=>{await mutate({method:'math.note',id:c.id,text:note.value});const d=drafts.get(c.id);if(d)delete d.note;await publishDrafts();})));noteSection.addEventListener('toggle',()=>{if(noteSection.open)expandedSections.add(noteDisclosureKey);else expandedSections.delete(noteDisclosureKey)});form.append(noteSection);
 refreshDraft();
 const edit=button('edit_cell','edit',()=>{if(editing&&draftChanged){status('draft_pending');return}if(editing)expandedEditors.delete(editorKey);else expandedEditors.add(editorKey);render();if(!editing)root.querySelector(`[data-focus="source-${c.id}"]`)?.focus();},{'aria-expanded':editing});
 return el('article',{class:'cell','data-cell':c.id,'data-selected':selected},el('div',{class:'cell-top'},el('button',{type:'button',class:'cell-number','aria-label':`${t('select_cell')} ${c.name}`,'aria-pressed':selected,onclick:()=>action(()=>selectCell(c.id)),text:String(c.id).padStart(2,'0')}),name,el('span',{class:'spacer'}),api&&c.has_ink?button('handwriting_reedit','handwriting',()=>action(()=>editHandwriting(c))):null,edit,button('remove','remove',()=>action(()=>mutate({method:'math.remove',id:c.id})))),form);
}
function dependencyGraph(){
 const graph=dependencyLayout(current.cells,current.dependencies||[]),stage=el('div',{class:'dependency-stage'}),scale=view==='dependencies'?dependencyZoom:Math.min(1,Math.max(160,root.clientWidth-36)/graph.width);stage.style.width=graph.width*scale+'px';stage.style.height=graph.height*scale+'px';stage.style.setProperty('--graph-scale',String(scale));
 const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');svg.setAttribute('viewBox',`0 0 ${graph.width} ${graph.height}`);svg.setAttribute('aria-hidden','true');svg.classList.add('dependency-edges');
 for(const edge of graph.edges){const path=document.createElementNS(svg.namespaceURI,'path');path.setAttribute('d',edge.path);if(edge.to===current.selected||edge.from===current.selected)path.classList.add('active');svg.append(path);const arrow=document.createElementNS(svg.namespaceURI,'path');arrow.setAttribute('d',edge.arrow);svg.append(arrow)}stage.append(svg);
 for(const node of graph.nodes){const c=node.cell;const nodeButton=el('button',{type:'button',class:'dependency-cell','aria-pressed':current.selected===c.id,'data-error':Boolean(c.calculation_error),title:c.expression,onclick:()=>action(async()=>{if(graphEditing!==c.id&&pendingDrafts())throw {code:'draft_pending'};graphEditing=c.id;await mutate({method:'math.select',id:c.id})})},el('strong',{text:c.name}),el('small',{text:c.calculation_error?t('recalculation_failed'):c.calculation?t(c.calculation.operation):t('source')}));nodeButton.style.left=node.x*scale+'px';nodeButton.style.top=node.y*scale+'px';stage.append(nodeButton);}
 return el('div',{class:'dependency-scroll','aria-label':t('dependency_graph')},stage);
}
function graphRemember(c,key,value){const d=drafts.get(c.id)||{};if(!d.graphBase)d.graphBase=definitionOf(c);drafts.set(c.id,d);remember(c.id,key,value)}
function graphEditor(c){
 if(!c)return null;
 const name=field('name',valueFor(c,'name'),{maxlength:48,'data-focus':`graph-name-${c.id}`,oninput:e=>{graphRemember(c,'name',e.target.value);refresh()}});
 const source=el('textarea',{class:'cell-source',rows:3,maxlength:2048,'aria-label':`${t('graph_source')} ${c.id}`,'data-focus':`graph-source-${c.id}`,oninput:e=>{graphRemember(c,'source',e.target.value);refresh()}});source.value=valueFor(c,'source');
 const format=valueFor(c,'source_format');
 const mode=el('select',{'aria-label':t('source_format'),onchange:e=>{const to=e.target.value;action(async()=>{const converted=await invoke('convert_source',{source:valueFor(c,'source'),fromFormat:format,toFormat:to});graphRemember(c,'source',converted);graphRemember(c,'source_format',to);await publishDrafts()})}},el('option',{value:'expression',text:t('expression_format')}),el('option',{value:'latex',text:'LaTeX'}));mode.value=format;
 const preview=el('div',{class:'latex-preview input-render'});
 bindLatexPreview(source,preview,{request:async text=>{const latex=format==='latex'?text:await invoke('convert_source',{source:text,fromFormat:'expression',toFormat:'latex'});return invoke('preview_latex',{source:latex,id:c.id})},translate:t,renderFormula:formula});
 const result=el('div',{class:'graph-output'});if(c.calculation_error)result.append(el('div',{class:'calculation-error',text:t(c.calculation_error)}));else if(c.output){result.append(el('div',{class:'small',text:t(c.output.operation)+' · '+t(c.output.trust)}),c.result_mathml?notebookResultFormula(c):el('div',{class:'numeric',text:c.result_text}));}
 const discard=()=>action(async()=>{const d=drafts.get(c.id);if(d)for(const key of ['name','source','source_format','graphBase'])delete d[key];keyboard=null;graphEditing=null;await publishDrafts()});
 const k=button('math_keyboard','keyboard',()=>{const start=source.selectionStart,end=source.selectionEnd;keyboard=keyboard?.id===c.id&&keyboard.kind==='graph'?null:{id:c.id,kind:'graph'};render();const next=root.querySelector(`[data-focus="graph-source-${c.id}"]`);if(next){next.focus();next.setSelectionRange(start,end)}},{onpointerdown:e=>e.preventDefault()});
 const out=el('section',{class:'graph-editor input-form','data-cell':c.id},el('div',{class:'graph-editor-title'},icon('edit'),el('strong',{text:t('edit_cell')}),el('span',{class:'spacer'}),button('discard_edit','close',discard)),el('div',{class:'graph-editor-row'},name,mode),source,el('div',{class:'graph-editor-row'},k,button('reference_help','info',()=>source.focus())),preview);
 if(keyboard?.id===c.id&&keyboard.kind==='graph')out.append(createMathKeyboard(source,{id:`graph-${c.id}`,mode:format,onClose:()=>{keyboard=null;render()}}));
 out.append(el('div',{class:'graph-editor-row'},button('apply','check',()=>action(async()=>{await commit(current.cells.find(cell=>cell.id===c.id));graphEditing=c.id;}),{class:'primary'}),button('discard_edit','undo',discard)),result);
 function refresh(){out.dataset.draft=String(['name','source','source_format'].some(key=>valueFor(c,key)!==c[key]));}refresh();return out;
}
function compactButton(){return button('compact','clean',()=>action(()=>mutate({method:'math.compact'})),{disabled:(current.graph_stats?.unused??0)===0?'':null})}
function showDependencies(){return action(()=>invoke('show_dependencies'));}
function dependencyWindow(){
 const zoom=el('input',{type:'range',min:.75,max:2.4,step:.05,value:dependencyZoom,'aria-label':t('graph_zoom'),'data-focus':'graph-zoom',oninput:e=>{dependencyZoom=Number(e.target.value);root.querySelector('.dependency-scroll').replaceWith(dependencyGraph())}});
 return el('section',{class:'panel dependency-window'},el('div',{class:'panel-header'},el('strong',{text:t('dependency_graph')}),el('span',{class:'spacer'}),zoom,button('save','save',()=>action(()=>fileAction('save'))),compactButton(),button('recalculate','reset',()=>action(()=>mutate({method:'math.recalculate',id:null})))),el('div',{class:'content dependency-window-content'},el('div',{class:'dependency-diagram'},dependencyGraph()),el('div',{class:'dependency-editor-pane'},graphEditor(current.cells.find(c=>c.id===current.selected)))),footer());
}

function environmentReport(r){
 const table=el('table',{class:'environment-table'},el('thead',{},el('tr',{},...['environment_field','environment_recorded','environment_current'].map(k=>el('th',{text:t(k)})))));
 const body=el('tbody');for(const key of ['os','arch','pointer_width','endian','core_version','numeric_model','cargo_lock_sha256','compiler','core_source_sha256','build']){
  const recorded=r.recorded_environment?.[key];body.append(el('tr',{class:r.environment_differences?.includes(key)?'environment-difference':''},el('th',{scope:'row',text:t('environment_'+key)}),el('td',{text:recorded==null?'—':typeof recorded==='object'?JSON.stringify(recorded):String(recorded)}),el('td',{text:typeof r.current_environment?.[key]==='object'?JSON.stringify(r.current_environment[key]):String(r.current_environment?.[key]??'—')})));
 }table.append(body);
 const details=disclosure('reproduction-environment',el('span',{text:t('environment')+' · '+t('environment_'+(r.environment_status||'unrecorded'))}),el('div',{class:'reproduction-tools'},button('environment_help','info',()=>{})),table);details.classList.add('environment-report');return details;
}
function reproductionPanel(){
 const controls=el('div',{class:'reproduction-tools'},button('export_reproduction','package',()=>action(async()=>{await flushDrafts();const path=await invoke('export_reproduction',{generation:current.generation,revision:current.revision});if(path)reproductionPath=path;})),button('verify_reproduction','replay',()=>action(async()=>{const generation=current.generation;const report=await invoke('verify_reproduction',{generation,allowCas:allowCasReplay});if(report&&current.generation===generation)reproductionReport=report;})),button('reproduction_help','info',()=>{}));
 const permission=el('input',{type:'checkbox',onchange:e=>allowCasReplay=e.target.checked});permission.checked=allowCasReplay;
 const out=el('div',{class:'reproduction-panel'},controls,label('allow_cas_replay',permission));
 if(reproductionPath)out.append(el('div',{class:'small reproduction-path',title:reproductionPath,text:t('reproduction_exported')+' · '+reproductionPath}));
 const r=reproductionReport;if(!r)return out;
 out.append(el('strong',{text:t(r.reproduced?'reproduction_matched':'reproduction_incomplete')}),el('div',{class:'small',text:r.document+' · '+r.branch+' · r'+r.revision}),el('div',{class:'small',text:t('repro_matched')+' '+r.matched+' · '+t('repro_error_reproduced')+' '+r.errors_reproduced+' · '+t('repro_mismatch')+' '+r.mismatched+' · '+t('repro_skipped')+' '+r.skipped}));
 out.append(environmentReport(r));
 if(!r.engine_matches)out.append(el('div',{class:'calculation-error',text:t('repro_engine_mismatch')+' · '+r.recorded_engine+' → '+r.current_engine}));
 for(const c of r.cells){const row=el('details',{class:'reproduction-cell'},el('summary',{text:c.name+' · '+t('repro_'+c.status)}));
  if(c.differences.length)row.append(el('div',{class:'small',text:c.differences.map(f=>t('repro_difference_'+f)).join(' · ')}));
  if(c.differences.includes('engine'))row.append(el('div',{class:'small',text:(c.expected.output?.engine||'—')+' → '+(c.actual?.output?.engine||'—')}));
  if(c.actual?.error)row.append(el('div',{class:'calculation-error',text:t(c.actual.error)}));
  if(c.result_mathml)row.append(formula(c.result_mathml));else if(c.result_text!=null)row.append(el('div',{class:'numeric',text:c.result_text}));
  if(c.result_preview_omitted)row.append(el('div',{class:'small',text:t('repro_preview_omitted')}));
  if(c.actual?.output)row.append(el('div',{class:'small',text:t(c.actual.output.trust)+' · '+c.actual.output.engine}));
  out.append(row);
 }
 out.append(el('div',{class:'small reproduction-checksum',title:r.package_sha256,text:'SHA-256 · '+r.package_sha256}));return out;
}
function casPanel(){
 const path=el('input',{type:'text','aria-label':t('cas_path'),title:t('cas_path'),placeholder:'/path/to/venv/bin/python3',maxlength:4096,'data-focus':'cas-path',oninput:e=>casPathDraft=e.target.value});path.value=casPathDraft??casRuntime?.python??'';
 return el('div',{class:'cas-settings'},path,el('div',{class:'reproduction-tools'},button('apply','apply',()=>action(async()=>{casRuntime=await invoke('configure_cas',{python:path.value.trim()});casPathDraft=null;})),button('cas_disable','close',()=>action(async()=>{casRuntime=await invoke('configure_cas',{python:null});casPathDraft=null;})),button('cas_help','info',()=>{})),el('div',{class:'small',text:casRuntime?.python?(casRuntime.version?'SymPy '+casRuntime.version:t('cas_configured')):t('not_configured')}));
}
function inspector(){
 const selected=current.cells.find(c=>c.id===current.selected),out=el('div',{class:'content side-content research-inspector'});
 const links=(key,ids)=>{const row=el('div',{class:'relationship-row'},el('span',{class:'small',text:t(key)}),el('div',{class:'relationship-links'}));if(!ids?.length)row.lastElementChild.append(el('span',{class:'quiet',text:'—'}));for(const id of ids||[]){const c=current.cells.find(c=>c.id===id);if(c)row.lastElementChild.append(el('button',{type:'button',class:'reference-chip',title:c.expression,onclick:()=>action(()=>selectCell(id)),text:c.name}));}return row;};
 out.append(el('div',{class:'section-title'},el('h2',{text:t('selected_cell')}),selected?button('edit_cell','edit',()=>{graphEditing=graphEditing===selected.id?null:selected.id;render()}):null));
 if(selected){out.append(el('div',{class:'selection-heading'},el('strong',{text:selected.name}),el('span',{class:'small',text:t('kind_'+(selected.kind||'scalar'))})),links('reference_sources',selected.dependencies),links('reference_users',selected.dependents));if(selected.calculation_error)out.append(el('div',{class:'calculation-error',text:t(selected.calculation_error)}));if(graphEditing===selected.id)out.append(graphEditor(selected));}
 else out.append(el('div',{class:'small',text:t('empty')}));
 out.append(el('div',{class:'section-title'},el('h2',{text:t('dependency_graph')}),button('dependency_help','info',()=>{}),button('formula_focus','float',showDependencies)),disclosure('diagram',el('span',{text:t('show_graph')}),dependencyGraph()));
 const diagnostics=el('div',{class:'diagnostics'},el('div',{class:'section-title'},el('span',{class:'small',text:`${current.graph_stats?.live??current.node_count} / ${current.node_count} ${t('nodes')} · ${current.graph_stats?.unused??0} ${t('unused_nodes')}`}),button('seg_help','info',()=>{}),compactButton()));
 if(selected){const nodeList=el('div',{class:'node-list'});if(inspection && inspection.key===inspectionKey(current)){for(const {id,node,children}of inspection.data.nodes.slice(0,60)){const args=Array.isArray(node.args)?node.args:[];const refs=children||args.filter(x=>typeof x==='number');nodeList.append(el('div',{class:'node'},el('span',{class:'node-id',text:`#${id}`}),el('span',{text:node.op==='reference'?'@'+node.args:node.op==='symbol'||node.op==='number'||node.op==='constant'?String(node.args):node.op==='call'?node.args[0]:node.args?.variable?`${node.op} · ${node.args.variable}`:node.op==='matrix'?`${node.args.rows}×${node.args.cols}`:node.op}),el('span',{class:'edge',text:refs.map(i=>`#${i}`).join(' ← ')})))}}else for(const symbol of selected.symbols)nodeList.append(el('div',{class:'node',text:symbol}));diagnostics.append(nodeList);}
 out.append(disclosure('seg',el('span',{text:t('seg_diagnostics')}),diagnostics));
 const list=el('ol',{class:'history-list'});for(const h of current.history)list.append(el('li',{class:'history-item'},el('span',{text:commandLabel(h.command)}),el('span',{class:'small',text:`${t(h.actor)} · ${h.branch} · r${h.revision}`})));if(!current.history.length)list.append(el('li',{class:'small',text:t('no_history')}));
 out.append(disclosure('history',el('span',{},icon('history'),el('span',{text:t('history')}),el('span',{class:'small',text:String(current.history.length)})),list));
 const mathjson=el('div',{},el('div',{class:'reproduction-tools'},button('export_mathjson','package',()=>action(async()=>{await flushDrafts();const path=await invoke('export_mathjson',{generation:current.generation,revision:current.revision});if(path)mathjsonPath=path; }),current.selected?{}:{disabled:''}),button('import_mathjson','open',()=>action(async()=>{await flushDrafts();const s=await invoke('import_mathjson',{generation:current.generation});if(s){accept(s);applyLayout(await invoke('reveal_notebook',{generation:current.generation}));}})),button('mathjson_help','info',()=>{})));
 if(mathjsonPath)mathjson.append(el('div',{class:'small reproduction-path',text:mathjsonPath}));
 out.append(disclosure('mathjson',el('span',{text:'MathJSON'}),mathjson));
 const openmath=el('div',{},el('div',{class:'reproduction-tools'},button('export_openmath','package',()=>action(async()=>{await flushDrafts();const path=await invoke('export_mathjson',{generation:current.generation,revision:current.revision,format:'openmath'});if(path)openmathPath=path;}),current.selected?{}:{disabled:''}),button('import_openmath','open',()=>action(async()=>{await flushDrafts();const s=await invoke('import_mathjson',{generation:current.generation,format:'openmath'});if(s){accept(s);applyLayout(await invoke('reveal_notebook',{generation:current.generation}));}})),button('openmath_help','info',()=>{})));
 if(openmathPath)openmath.append(el('div',{class:'small reproduction-path',text:openmathPath}));
 out.append(disclosure('openmath',el('span',{text:'OpenMath'}),openmath));
 out.append(disclosure('cas',el('span',{text:'CAS · SymPy'}),casPanel()));
 out.append(disclosure('reproduction',el('span',{text:t('reproduction')}),reproductionPanel()));

 return out;
}

function conditionLabel(s){if(s.startsWith('root interval width ≤ '))return t('root_max_width')+' ≤ '+s.slice('root interval width ≤ '.length);if(s==='one distinct real root per isolating interval')return t('sturm_isolate');if(s==='distinct real roots counted by exact Sturm variations')return t('sturm_count');if(s.includes(': ∈ '))return s.replace(': ∈ ',' ∈ ').replace(/, nonzero$/,', '+t('nonzero'));if(s==='real roots; rational factorization checked in Rust; linear/quadratic factors only; not a formal proof')return t('polynomial_roots_checked');if(s==='factorization over rationals; coefficient identity checked in Rust')return t('factor_checked');if(s==='real roots; symbolic solver, not a formal proof')return t('real_roots');if(s==='antiderivative; add arbitrary constant C')return t('antiderivative');return s.replace(/: (Unspecified|Real|Nonnegative|Positive|Nonpositive|Negative|Complex|unspecified|real|nonnegative|positive|nonpositive|negative|complex)(, nonzero)?$/,(_,d,n)=>': '+t(d.toLowerCase())+(n?', '+t('nonzero'):''))}
function commandLabel(c){const key=c.method?.replace('math.','');return `${t(c.operation||({define:'source',define_latex:'source',assume:'assumptions',branch_research:'research_approve_branch',select:'objects',checkout:'branch',rename:'name'}[key]||key))}${c.name?` · ${c.name}`:''}${c.symbol?` · ${c.symbol}`:''}`}
function panel(name){if(name==='surface')return surfacePanel();const body=name==='objects'?objects():name==='notebook'?notebook():inspector();return el('section',{class:'panel'},header(name),body,footer(),el('div',{class:'dock-preview'}))}
function surfaceSelect(id){return action(async()=>{surface=await invoke('surface_command',{command:{kind:'select',id:Number(id)}});})}
function surfaceParameterActions(cell,generation,revision){
 return {
  preview:values=>api.core.invoke('surface_command',{command:{kind:'parameters',cell,values},generation,revision}),
  apply:values=>action(async()=>{
   const result=await api.core.invoke('edit',{generation,request:{expected_revision:revision,actor:'human',
    command:{method:'math.substitute',id:cell,values}}});
   accept(result);
  }),
  report:e=>status(e.code||'error',e.detail||''),
 };
}
async function syncSurfaceForDocument(generation){
 try{
  const state=await invoke('surface_state');
  if(current?.generation===generation && state.generation===generation && !surface){
   surface=state;
   if(!busy)render();
  }
 }catch(e){status(e.code||'error')}
}
function surfaceControlStamp(s){
 return JSON.stringify([s?.mode,s?.generation,s?.revision,s?.cell,s?.comparisons,Object.keys(s?.parameters??{})]);
}
function surfacePanel(){
 document.body.classList.add('surface-body');
 const choose=el('select',{'aria-label':t('surface_cell'),onchange:e=>surfaceSelect(e.target.value)},...current.cells.map(c=>el('option',{value:c.id,text:c.name})));choose.value=String(surface?.cell||'');
 const compareKey=sectionKey('surface-compare');
 const compare=el('details',{class:'surface-compare-menu',...(expandedSections.has(compareKey)?{open:''}:{})},el('summary',{title:t('surface_compare'),'aria-label':t('surface_compare')},icon('layers')));
 compare.addEventListener('toggle',()=>{if(compare.open)expandedSections.add(compareKey);else expandedSections.delete(compareKey)});
 const choices=el('div',{class:'surface-compare-choices'},el('div',{class:'section-title'},el('strong',{text:t('surface_compare')}),button('surface_compare_help','info',()=>{})));
 for(const cell of current.cells.filter(c=>c.id!==surface?.cell)){
  const checked=surface?.comparisons?.includes(cell.id)||false;
  const input=el('input',{type:'checkbox',checked,'aria-label':t('surface_compare')+' '+cell.name,onchange:e=>action(async()=>{const ids=(surface?.comparisons||[]).filter(id=>id!==cell.id);if(e.target.checked)ids.push(cell.id);surface=await invoke('surface_command',{command:{kind:'compare',ids}});})});
  input.disabled=!surface?.cell||(!checked&&(surface?.comparisons?.length||0)>=3);
  choices.append(el('label',{},input,el('span',{text:cell.name})));
 }
 if(!current.cells.some(c=>c.id!==surface?.cell))choices.append(el('span',{class:'small',text:t('surface_compare_empty')}));
 choices.append(button('surface_compare_clear','clean',()=>action(async()=>{surface=await invoke('surface_command',{command:{kind:'compare',ids:[]}})})));
 compare.append(choices);
 const preset=button('surface_example','add',()=>action(async()=>{let i=1;while(current.cells.some(c=>c.name==='surface'+i))i++;await mutate({method:'math.define_latex',id:null,name:'surface'+i,source:'\\sin(a\\cdot x)\\cos(y)'});surface=await invoke('surface_command',{command:{kind:'select',id:current.selected}});}));
 const range=(axis,index)=>el('input',{type:'number',step:'any',value:surface?.[axis+'_range']?.[index]??(index?5:-5),'aria-label':t('surface_'+axis+'_'+(index?'max':'min')),'data-focus':'range-'+axis+'-'+index});
 const xmin=range('x',0),xmax=range('x',1),ymin=range('y',0),ymax=range('y',1);
 const applyRange=()=>action(async()=>{if([xmin,xmax,ymin,ymax].some(n=>!n.value||!n.validity.valid))throw {code:'surface_range'};surface=await invoke('surface_command',{command:{kind:'range',x:[Number(xmin.value),Number(xmax.value)],y:[Number(ymin.value),Number(ymax.value)]}})});
 const row=(axis,min,max)=>el('div',{class:'surface-row'},el('span',{class:'surface-range-axis',text:axis+' ∈'}),min,el('span',{text:'…'}),max,button('apply','check',applyRange));
 const selected=current.cells.find(c=>c.id===surface?.cell);
 const parameterKey=sectionKey('surface-parameters');
 const parameterControls=surface?.generation===current.generation && surface?.revision===current.revision && selected
   ? parameterMenu({view:surface,cell:selected,open:expandedSections.has(parameterKey),
       toggle:open=>open?expandedSections.add(parameterKey):expandedSections.delete(parameterKey),
       ...surfaceParameterActions(selected.id,current.generation,current.revision)}) : null;
 const curve=surface?.mode==='curve';
 const modes=el('div',{class:'graph-modes'},...['curve','surface'].map((mode,i)=>
   el('button',{type:'button',text:i?'3D':'2D','aria-pressed':(surface?.mode||'surface')===mode,
     disabled:selected?null:'',onclick:()=>action(async()=>{surface=await invoke('surface_command',{command:{kind:'select',id:selected.id,mode}})})})));
 const controls=el('div',{class:'surface-controls'+(curve?' curve-controls':'')},
   el('div',{class:'surface-row'},modes,choose,...(curve?[]:[preset,compare,parameterControls,button('surface_wire','plot',()=>action(async()=>{surface=await invoke('surface_command',{command:{kind:'wire',enabled:!surface?.wire}})}),{'aria-pressed':surface?.wire||false}),button('surface_reset','reset',()=>action(async()=>{surface=await invoke('surface_command',{command:{kind:'reset'}})})),button('surface_help','info',()=>{})])),
   row('x',xmin,xmax),curve?null:row('y',ymin,ymax));
 const formula=el('div',{class:'surface-formula'});if(selected){const m=el('div',{class:'surface-math'});m.innerHTML=selected.resolved_mathml||selected.mathml;if(selected.kind!=='equation')formula.append(el('span',{class:'surface-z',text:curve?'y =':'z ='}));formula.append(m);}else formula.textContent=t('surface_empty');
 const stage=el('div',{class:'surface-stage',tabindex:0,'aria-label':curve?'2D':t('surface_help')});
 let drag=null,pending=false,queued=null;const send=async(command)=>{queued=command;if(pending)return;pending=true;try{while(queued){const next=queued;queued=null;surface=await invoke('surface_command',{command:next});}}catch(e){queued=null;status(e.code||'error')}finally{pending=false}};
 stage.onpointerdown=e=>{if(curve||e.button!==0||!surface)return;stage.setPointerCapture(e.pointerId);drag={x:e.clientX,y:e.clientY,orbit:[...surface.orbit]};};
 stage.onpointermove=e=>{if(drag)send({kind:'orbit',yaw:drag.orbit[0]-(e.clientX-drag.x)*.008,pitch:Math.max(-1.45,Math.min(1.45,drag.orbit[1]+(e.clientY-drag.y)*.008)),zoom:drag.orbit[2]})};
 stage.onpointerup=e=>{if(stage.hasPointerCapture(e.pointerId))stage.releasePointerCapture(e.pointerId);drag=null};stage.onpointercancel=()=>drag=null;
 stage.onwheel=e=>{if(curve)return;e.preventDefault();if(surface)send({kind:'orbit',yaw:surface.orbit[0],pitch:surface.orbit[1],zoom:Math.max(.35,Math.min(3,surface.orbit[2]*Math.exp(-e.deltaY*.002)))})};
 stage.onkeydown=e=>{if(curve||!surface||!['ArrowLeft','ArrowRight','ArrowUp','ArrowDown','+','-','Home'].includes(e.key))return;e.preventDefault();if(e.key==='Home'){send({kind:'reset'});return}const [yaw,pitch,zoom]=surface.orbit;send({kind:'orbit',yaw:yaw+(e.key==='ArrowLeft'?-.1:e.key==='ArrowRight'?.1:0),pitch:Math.max(-1.45,Math.min(1.45,pitch+(e.key==='ArrowUp'?.1:e.key==='ArrowDown'?-.1:0))),zoom:Math.max(.35,Math.min(3,zoom*(e.key==='+'?1.1:e.key==='-'?.9:1)))})};
 const overlay = el('div', {class: 'surface-overlay'});
 stage.append(el('div', {class: 'surface-axis-labels'}));
 const caption = selected ? el('div', {
   class: 'surface-caption', tabindex: 0, role: 'region', 'aria-label': t('source'),
 }, formula) : null;
 // Keep the scrolling equation outside the plotting surface's pointer handlers.
 const viewport = el('div', {class: 'surface-view'}, stage,
   el('div', {class: 'surface-hud'}, caption, overlay));
 return el('section', {class: 'panel surface-panel'}, header('surface'), controls,
   viewport, el('div', {class: 'graph-bar-slot'}),
   el('div', {class: 'surface-status'}), el('div', {class: 'dock-preview'}));
}
function updateSurface(scope=root){
 const n=scope.querySelector('.surface-status');if(!n||!surface)return;
 const bar=scope.querySelector('.graph-bar-slot');
 const stamp=[surface.epoch,surface.sampling,surface.status].join('/');
 if(bar && bar.dataset.stamp!==stamp){bar.dataset.stamp=stamp;bar.replaceChildren(playbackBar(surface,invoke,status));}
 updateParameterInputs(scope,surface.parameters);
 n.dataset.error=String(!['ready','working'].includes(statusKey));n.title=detail;
 n.textContent=!['ready','working'].includes(statusKey)?t(statusKey):surface.sampling?t('working'):surface.status==='ready'?`${surface.mode!=='curve'&&surface.comparisons?.length?`${surface.layers.filter(l=>l.status==='ready').length}/${surface.layers.length} ${t('surface_count')} · `:''}${surface.samples} · float64 · r${surface.revision}`:t(surface.status);
 const overlay=scope.querySelector('.surface-overlay');if(overlay){overlay.replaceChildren();if(surface.status!=='ready')overlay.append(el('span',{class:'surface-message',text:t(surface.status)}));if(surface.heights)overlay.append(el('span',{class:'surface-heights',text:`${surface.mode==='curve'?'y':'z'} ∈ [${surface.heights.map(v=>Number(v.toPrecision(5))).join(', ')}]`}),el('span',{class:'surface-legend',text:`${surface.mode==='curve'?'x · y':'x · y · z'}  /  ${t('approximate')}${surface.omitted?' · '+surface.omitted+' '+t('surface_omitted'):''}${surface.masked_cells?' · '+t('surface_masked_cells',{count:surface.masked_cells}):''}${surface.clipped_faces?' · '+t('surface_clipped_faces',{count:surface.clipped_faces}):''}${surface.recovered_cells?' · '+t('surface_recovered_cells',{count:surface.recovered_cells}):''}`}));}
 if(overlay&&surface.mode!=='curve'&&surface.comparisons?.length){const list=el('div',{class:'surface-layer-list','aria-label':t('surface_compare'),onpointerdown:e=>e.stopPropagation(),onwheel:e=>e.stopPropagation()});for(const layer of surface.layers||[]){
  const swatch=el('span',{class:'surface-layer-swatch'});swatch.style.backgroundColor=`rgb(${layer.color.join(',')})`;
  const row=el('div',{class:'surface-layer',title:layer.status==='ready'?`${layer.name} · z ∈ [${layer.heights?.join(', ')}] · ${layer.samples}${layer.masked_cells?' · '+t('surface_masked_cells',{count:layer.masked_cells}):''}${layer.clipped_faces?' · '+t('surface_clipped_faces',{count:layer.clipped_faces}):''}${layer.recovered_cells?' · '+t('surface_recovered_cells',{count:layer.recovered_cells}):''}`:layer.name+' · '+t(layer.status)},swatch,el('span',{text:layer.name}),layer.status!=='ready'?el('span',{class:'surface-layer-error',text:'⚠','aria-label':t(layer.status)}):null);
  if(layer.id!==surface.cell)row.append(button('surface_compare_remove','close',()=>action(async()=>{surface=await invoke('surface_command',{command:{kind:'compare',ids:surface.comparisons.filter(id=>id!==layer.id)}});}),{'aria-label':t('surface_compare_remove')+' '+layer.name}));list.append(row);
 }overlay.append(list);}
 renderSurfaceAxes(scope.querySelector('.surface-stage'),surfaceAxes,surface);
}
function render(){if(!current&&!view.startsWith('split'))return;
 const focus=document.activeElement?.dataset.focus,selection=document.activeElement?.selectionStart,selectionEnd=document.activeElement?.selectionEnd;const scrolls=[...root.querySelectorAll('.content')].map(e=>e.scrollTop);
 if(view.startsWith('split')){const focused=document.activeElement?.classList.contains('splitter');root.replaceChildren(bindSplitter());if(focused)root.firstElementChild.focus();return}
 if(view==='comparison'){showBranchComparison();return;}if(view==='toolbar')root.replaceChildren(toolbar());else if(view==='dependencies')root.replaceChildren(dependencyWindow());else if(view==='preview')root.replaceChildren(el('div',{class:'preview-shell'},toolbar(),el('div',{class:'preview-panels'},...['objects','notebook','inspector'].map(panel))));else root.replaceChildren(panel(view));
 if(view==='surface')updateSurface();
 const dependencyDialog=document.querySelector('dialog.dependency-dialog');if(dependencyDialog)dependencyDialog.querySelector('.dependency-scroll').replaceWith(dependencyGraph());
 root.querySelectorAll('.content').forEach((e,i)=>e.scrollTop=scrolls[i]||0);
 if(revealCell!=null&&(view==='notebook'||view==='preview')){const cell=root.querySelector(`.cell[data-cell="${revealCell}"]`);if(cell){cell.scrollIntoView({block:'nearest',behavior:'auto'});revealCell=null;}}
 if(focus){const f=[...root.querySelectorAll('[data-focus]')].find(n=>n.dataset.focus===focus);f?.focus();if(f&&selection!=null)f.setSelectionRange(selection,selectionEnd??selection)}
 if(!api||busy){
  const controls=busy?'button,input,select,textarea':'button:not(.formula-zoom),input,select,textarea';
  root.querySelectorAll(controls).forEach(e=>e.disabled=true);
 }
}
async function showJson(){if(!api)return;await action(async()=>{const text=await invoke('export_document');const textarea=el('textarea',{'aria-label':t('json'),readonly:''});textarea.value=text;const dialog=el('dialog',{},el('div',{class:'dialog-head'},el('strong',{text:t('json')}),button('close','close',()=>dialog.close())),textarea,button('copy','json',()=>textarea.select()));dialog.addEventListener('close',()=>dialog.remove());document.body.append(dialog);dialog.showModal();});}
document.addEventListener('pointerdown',e=>{for(const menu of root.querySelectorAll('.surface-compare-menu[open]'))if(!menu.contains(e.target))menu.open=false;});
document.addEventListener('keydown',e=>{if(e.key==='Escape')root.querySelectorAll('.surface-compare-menu[open]').forEach(menu=>menu.open=false);});
root.addEventListener('click',e=>{if(view==='comparison')return;const reference=e.target.closest?.('[data-reference]');if(reference){const cell=current.cells.find(c=>c.name===reference.dataset.reference);if(cell)action(()=>selectCell(cell.id));}});
root.addEventListener('keydown',e=>{if(e.key==='Enter'&&!e.ctrlKey&&!e.metaKey&&e.target.matches?.('[data-reference]')){e.preventDefault();e.target.dispatchEvent(new MouseEvent('click',{bubbles:true}));}});
document.addEventListener('keydown',e=>{if(view==='comparison'||document.querySelector('.snippet-dialog[open]'))return;if((e.metaKey||e.ctrlKey)&&!e.shiftKey&&e.key.toLowerCase()==='n'){e.preventDefault();action(()=>fileAction('new_document'))} if((e.metaKey||e.ctrlKey)&&e.key.toLowerCase()==='o'){e.preventDefault();action(()=>fileAction('open_document'))} if((e.metaKey||e.ctrlKey)&&e.key.toLowerCase()==='s'){e.preventDefault();action(()=>fileAction(e.shiftKey?'save_as':'save'))}if((e.metaKey||e.ctrlKey)&&e.key==='z'&&!e.target.closest('input,textarea')){e.preventDefault();action(()=>mutate({method:e.shiftKey?'math.redo':'math.undo'}))}if((e.metaKey||e.ctrlKey)&&e.key==='Enter'){const c=current.cells.find(c=>c.id===Number(e.target.closest('[data-cell]')?.dataset.cell));if(c){e.preventDefault();action(async()=>{await commit(c);await mutate({method:'math.transform',id:c.id,operation:'compute',variable:'x',bindings:{}})})}}});
async function start(){if(!api){try{current=await(await fetch('./preview.json')).json();layout={revision:0,locale,floating:[],floating_groups:[],root:{kind:'split',first:{kind:'tabs',panels:['objects'],active:'objects'},second:{kind:'split',first:{kind:'tabs',panels:['notebook'],active:'notebook'},second:{kind:'tabs',panels:['inspector'],active:'inspector'}}}};render()}catch{root.textContent=t('preview')}return}
 try{await api.event.listen('symbio://file-busy',e=>{root.inert=e.payload});if(view==='surface'){document.body.classList.add('surface-body');surface=await invoke('surface_state');await api.event.listen('symbio://surface-axes',e=>{surfaceAxes=e.payload;renderSurfaceAxes(root.querySelector('.surface-stage'),surfaceAxes,surface)});await api.event.listen('symbio://surface',e=>{if(current&&e.payload.generation!==current.generation)return;const previous=surfaceControlStamp(surface);surface=e.payload;if(previous!==surfaceControlStamp(surface)&&!busy)render();else updateSurface()})}await api.event.listen('symbio://prepare-save',()=>{if(pendingDrafts()&&!busy)action(flushDrafts)});await api.event.listen('symbio://changed',e=>accept(e.payload));await api.event.listen('symbio://layout',e=>applyLayout(e.payload));await api.event.listen('symbio://close-blocked',()=>status('unsaved_changes'));await api.event.listen('symbio://panel-error',e=>status(e.payload));await api.event.listen('symbio://dock-preview',e=>document.body.dataset.drop=e.payload?.target===view?e.payload.zone:'');bindDock();if(!view.startsWith('split')){current=await invoke('snapshot');casRuntime=await invoke('cas_state');}await api.event.listen('symbio://cas',e=>{casRuntime=e.payload;casPathDraft=null;if(!busy)render()});applyLayout(await invoke('workspace_state'));render();refreshInspection();}catch(e){root.textContent=t(e.code||'error')};}
void start().then(()=>{
 if(api&&view==='toolbar'&&current)void invoke('show_recovery',{onlyIfAvailable:true}).catch(e=>status(e.code||'error',e.detail||''));
});
