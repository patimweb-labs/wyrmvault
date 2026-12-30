const test = require("node:test");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const fs = require("node:fs");
const code = fs.readFileSync(__dirname + "/chrome/background.js","utf8");
const origin = "https://vault.example";
const login = {origin,user:"sample",password:"synthetic"};
function page(){
  const form={getAttribute:()=>"/login"};
  const input=type=>({type,form,value:"",autocomplete:"",matches:()=>false,closest:()=>null,
    getClientRects:()=>[1],dispatchEvent:()=>{}});
  const fields=[input("text"),input("password")];
  const document={visibilityState:"visible",baseURI:origin,querySelectorAll:s=>s==="input"?fields:[]};
  const context=vm.createContext({chrome:{runtime:{onMessage:{addListener(){}},onConnect:{addListener(){}},onInstalled:{addListener(){}}}},top:1,self:1,
    location:new URL(origin),URL,document,getComputedStyle:()=>({visibility:"visible",opacity:"1"}),Event});
  vm.runInContext(code,context);
  return {context,form,fields,run:arg=>context.loginForm(origin,"token",arg)};
}
test("explicit one-shot fill",()=>{
  const {run,fields}=page();
  assert.equal(run(login),false);
  assert.equal(run(null),true);
  assert.equal(fields[1].value,"");
  assert.equal(run(login),true);
  assert.equal(fields[0].value,login.user);
  assert.equal(fields[1].value,login.password);
  assert.equal(run(login),false);
});
for (const [name,change] of Object.entries({
  navigation:p=>p.context.location=new URL("https://other.example"),
  frame:p=>p.context.top=3,
  hidden:p=>p.context.document.visibilityState="hidden",
  ambiguous:p=>p.fields.push(p.fields[1]),
  replaced:p=>p.fields[1]={...p.fields[1]},
  registration:p=>p.fields[1].autocomplete="new-password",
  redirect:p=>p.form.getAttribute=()=>"https://other.example/login",
  readonly:p=>p.fields[1].matches=()=>true
})) test("reject "+name,()=>{
  const p=page();assert.equal(p.run(null),true);change(p);
  assert.equal(p.run(login),false);
  assert.ok(p.fields.every(el=>!el.value));
});
test("reject switched tab between confirmation and injection",async()=>{
  const p=page();
  let active=1;
  p.context.crypto={randomUUID:()=>"test"};
  Object.assign(p.context.chrome,{
    tabs:{query:async()=>[{id:active,url:origin}]},
    scripting:{executeScript:async({func,args})=>[{result:func(...args)}]}
  });
  p.context.chrome.runtime.sendNativeMessage=async()=>{active=2;return login;};
  assert.equal(await p.context.start(1),"!");
  assert.equal(p.fields[1].value,"");
});
