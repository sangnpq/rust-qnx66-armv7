"""Read `v_<name>` values from GNU assembler output (bb10-cc -S or rustc --emit asm)."""
import re,sys
def unesc(s):
    out=bytearray(); i=0
    while i<len(s):
        ch=s[i]
        if ch=='\\':
            n=s[i+1]
            if n in '01234567':
                j=i+1; d=''
                while j<len(s) and len(d)<3 and s[j] in '01234567': d+=s[j]; j+=1
                out.append(int(d,8)); i=j; continue
            m={'n':10,'t':9,'r':13,'b':8,'f':12,'\\':92,'"':34}
            if n=='x':
                j=i+2; d=''
                while j<len(s) and s[j] in '0123456789abcdefABCDEF': d+=s[j]; j+=1
                out.append(int(d,16)&255); i=j; continue
            out.append(m[n]); i+=2; continue
        out.append(ord(ch)); i+=1
    return bytes(out)
def parse(path):
    vals={}; cur=None
    for line in open(path):
        s=line.strip()
        m=re.match(r'^(v_\w+):',s)
        if m: cur=m.group(1)[2:]; continue
        if not cur: continue
        m=re.match(r'^\.(word|long|4byte)\s+(-?\w+)',s)
        if m: vals[cur]=int(m.group(2),0); cur=None; continue
        m=re.match(r'^\.(ascii|asciz)\s+"(.*)"$',s)
        if m:
            b=unesc(m.group(2))+(b'\0' if m.group(1)=='asciz' else b'')
            vals[cur]=int.from_bytes(b[:4],'little'); cur=None; continue
        if s.startswith(('.space','.zero')): vals[cur]=0; cur=None
    return vals
