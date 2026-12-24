// Form helpers shared by the two synthetic statements. All accepted money
// crosses the wire as integer fen. Currency formatting never rounds a price.
import { $, action, esc, number, opts } from './common.js';

export const count=n=>Number.isSafeInteger(n) && n>=0;
export const money=n=>n==null?'待核':(n<0?'−':'')+'¥'+number(Math.floor(Math.abs(n)/100))+'.'+
  String(Math.abs(n)%100).padStart(2,'0');
export function fields(spec,d,keys,wide=false,disabled=[]) {
  return `<div class="tc-fields">${keys.map(k=>{
    const [name,unit,,cents]=spec[k];
    return `<div class="tc-field${wide?' tc-wide':''}"><label for="tb-${k}">${name}</label>
      <div><input type="text" autocomplete="off" id="tb-${k}" data-business="${k}"
      inputmode="${cents?'decimal':'numeric'}" value="${esc(d[k])}" ${disabled.includes(k)?'disabled':''}>
      <span>${unit}</span></div></div>`;
  }).join('')}</div>`;
}
export function values(spec,d,disabled=[]) {
  const result={};
  const errors={};
  for (const [k,[label,,max,cents,min=0]] of Object.entries(spec)) {
    if (disabled.includes(k)) {result[k]=null;continue;}
    const raw=d[k];
    const format=cents?/^(?:0|[1-9]\d*)(?:\.\d{1,2})?$/:/^(?:0|[1-9]\d*)$/;
    const [whole,frac='']=raw.split('.');
    const v=cents?Number(whole)*100+Number(frac.padEnd(2,'0')):Number(raw);
    if (!format.test(raw) || !count(v) || v>max || v<min)
      errors[k]=`${label}须在 ${min} 至 ${number(cents?max/100:max)} 之间，${cents?'最多两位小数':'使用整数'}。`;
    result[k]=v;
  }
  return {result,errors};
}
export function validate(spec,errors) {
  for (const key of Object.keys(spec)) {
    $(`#tb-${key}`)?.setAttribute('aria-invalid',String(!!errors[key]));
  }
  return Object.values(errors)[0]||'';
}
export const choose=(key,items,value,title)=>`<label class="tc-wide">${title}
  <select data-business="${key}" id="tb-${key}">${opts(items,value)}</select></label>`;
export const toggle=(key,label,value,disabled=false)=>`<label class="tb-check">
  <input data-business="${key}" id="tb-${key}" type="checkbox" ${value?'checked':''}
  ${disabled?'disabled':''}><span>${label}</span></label>`;
export const button=(key,label,v,current,cls='')=>`<button type="button" data-do="business-option"
  class="${cls}" data-value="${key}/${v}"${current==null?'':` aria-pressed="${String(v)===String(current)}"`}>${label}</button>`;
export const picker=(key,name,items,value)=>`<div class="segments tk-seg" role="group" aria-label="${name}">
  ${Object.entries(items).map(([k,text])=>button(key,text,k,value)).join('')}</div>`;
export const form=(title,body)=>`<section class="card tc-form tb-form" aria-label="${title}">
  <div class="card-head"><h2>${title}</h2>${action('重置','business-reset','','as-link','refresh')}</div>
  ${body}</section>`;
export const metrics=items=>`<section class="card tc-kpis tb-metrics" aria-label="演练核算摘要">
  ${items.map(([label,v,note,tone=''])=>`<div><span>${label}</span>
    <strong class="${tone}${money(v).length>10?' tb-large':''}">${money(v)}</strong><small>${note}</small></div>`).join('')}</section>`;
export const columns=(item,keys)=>item && Object.keys(item).length===keys.length && keys.every(k=>Object.hasOwn(item,k));
export const tone=v=>v==null?'':v<0?'tk-loss':v>0?'tk-gain':'';
