"""Run against disposable copies only. Never print server configuration or credentials."""
import hashlib, os, shutil, subprocess, tempfile, time, urllib.request, urllib.parse
from pathlib import Path
base=Path(os.environ["STAR_FX_BASE"]).resolve()
exe=Path(os.environ["STAR_FX_EXE"]).resolve()
agent=Path(os.environ["STAR_AGENT"]).resolve()
name="neroclothing_test"
cfg=(base/"str_test_min.cfg").read_text(encoding="utf-8-sig")
assert [x.strip() for x in cfg.splitlines() if x.startswith("endpoint")] == ["endpoint_add_tcp \"127.0.0.1:30125\"","endpoint_add_udp \"127.0.0.1:30125\""]
assert all(x.split()[0] in ("endpoint_add_tcp","endpoint_add_udp","sv_licenseKey","sv_maxclients","ensure") for x in cfg.splitlines() if x.strip())
def sha(b):return hashlib.sha1(b).hexdigest()
def get(f,h):
 url="http://127.0.0.1:30125/files/"+name+"/"+urllib.parse.quote(f.name)+"?hash="+h
 try:
  with urllib.request.urlopen(url,timeout=4) as r:return sha(r.read())
 except urllib.error.HTTPError as e:
  if e.code!=403:raise
  if not hasattr(get,"blocked"):print("HTTP 403",e.read(110));get.blocked=True
  return None
def run(action):
 log=open(d/"fx.log","wb")
 proc=subprocess.Popen([exe,"+exec","test.cfg"],cwd=d,stdin=subprocess.PIPE,stdout=log,stderr=subprocess.STDOUT)
 try:
  for i in range(120):
   lines=(d/"fx.log").read_bytes()
   if proc.poll()!=None:
    raise RuntimeError("FX exited: "+str([x for x in ["license","429","timeout","authentication failed","bind","Error","failure"] if x.encode() in lines]))
   if b"Started resource neroclothing_test" in lines:
    time.sleep(1)
    break
   time.sleep(.5)
  else:raise RuntimeError("Resource startup timeout")
  assert list(cache.glob("z*")), "no cache"
  action()
 finally:
  if proc.poll() is None:
   try:proc.communicate(b"quit\n",timeout=8)
   except subprocess.TimeoutExpired: proc.terminate();proc.wait()
  log.close()
  # A child process may retain the inherited output handle briefly on Windows.
  for _ in range(100):
   try:
    (d/"fx.log").unlink(missing_ok=True)
    break
   except PermissionError:time.sleep(.1)
def test():
 for i,f in enumerate(files[:3]):
  old=sha(f.read_bytes())
  link=cache/("z"+old)
  assert get(f,old) in (None,old) and os.path.samefile(link,f)
  new=files[-1].read_bytes()
  if i==0:f.write_bytes(new)
  if i==1:f.unlink();f.write_bytes(new)
  if i==2:
   tmp=f.with_suffix(".tmp")
   tmp.write_bytes(new)
   tmp.replace(f)
  print(["overwrite","recreate","replace"][i],"cache matches",sha(link.read_bytes())==old,"HTTP matches",get(f,old)==old if not hasattr(get,"blocked") else "untested",flush=True)
  assert (sha(link.read_bytes())==old)==(i!=0)
  if not hasattr(get,"blocked"):assert (get(f,old)==old)==(i!=0)
 if hasattr(get,"blocked"):return
 f=files[-1]
 old=sha(f.read_bytes())
 (cache/("z"+old)).unlink()
 try:print("removed link HTTP",get(f,old)==old)
 except urllib.error.HTTPError as e:print("removed link HTTP",e.code)
with tempfile.TemporaryDirectory(prefix="star-fx-") as tmp:
 d=Path(tmp)
 (d/"test.cfg").write_text(cfg+"\nsv_master1 \"\"\n")
 root=d/"resources"/name
 shutil.copytree(base/"resources"/"[test]"/name,root)
 files=sorted(root.rglob("*.ydd"))
 cache=d/"cache"/"files"/name/"stream_cache"
 src=base/"resources"/"[test]"/name
 if not os.environ.get("STAR_FX_SKIP_CONTROL"):
  run(test)
  shutil.rmtree(d/"cache")
  shutil.rmtree(root)
  shutil.copytree(src,root)
 local=d/"local"
 shutil.copytree(src,local)
 def snapshot(folder):return {f.relative_to(folder):sha(f.read_bytes()) for f in folder.rglob("*") if f.is_file()}
 before=snapshot(root)
 for ext in ("ydd","ytd"):
  a,b=sorted(local.rglob("*."+ext))[:2]
  shutil.copyfile(b,a)
  shutil.copyfile(b,a.with_name("new."+ext))
 with (local/"fxmanifest.lua").open("a") as m:m.write("\n-- test revision\n")
 after=snapshot(local)
 def execute(*args):subprocess.run([agent,*args],check=True)
 def verify(tree):
  assert snapshot(root)==tree
  for k,h in tree.items():
   if k.suffix==".lua":continue
   assert sha((cache/("z"+h)).read_bytes())==h,k
   if not hasattr(get,"blocked"):assert get(k,h) in (None,h)
 def live():
  verify(before)
  execute("stage",local,root)
  verify(before)
  print("Running server: original pack and cache intact after upload")
  # Separate negative control on the disposable tree only.
  other=d/"other"
  shutil.copytree(local,other)
  root.rename(d/"active")
  other.rename(root)
  assert snapshot(root)==after
  for k,h in before.items():
   if k.suffix!=".lua":assert sha((cache/("z"+h)).read_bytes())==h
  root.rename(other)
  (d/"active").rename(root)
  print("Folder exchange: cached stream hashes intact")
 run(live)
 execute("prestart",root)
 run(lambda:verify(after))
 print("Restart: new pack and cache verified")
 execute("rollback",root)
 run(lambda:verify(before))
 print("Rollback: old pack and cache verified")
 (d/"test.cfg").unlink(missing_ok=True)
