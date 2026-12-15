import socket, threading, time, sys
log=open('/tmp/sim/vara.log','a')
def L(s): log.write(time.strftime('%H:%M:%S ')+s+'\n'); log.flush()
cs=socket.socket(); cs.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1); cs.bind(('127.0.0.1',8300)); cs.listen(1)
ds=socket.socket(); ds.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1); ds.bind(('127.0.0.1',8301)); ds.listen(1)
while True:
    c,_=cs.accept(); d,_=ds.accept(); L('client')
    st={'link':None}
    def out(s): c.sendall((s+'\r').encode()); L('> '+s)
    def tx(): out('PTT ON'); time.sleep(0.6); out('PTT OFF')
    def datar():
        while True:
            try: b=d.recv(4096)
            except: return
            if not b: return
            L('DATA< '+b.decode(errors='replace'))
            if st['link']:
                tx(); out('BUFFER 0'); time.sleep(0.5)
                d.sendall(('QSL ' + b.decode(errors='replace').strip() + ' 73\r').encode()); out('SN 4.5')
    threading.Thread(target=datar,daemon=True).start()
    def cq():
        time.sleep(3); out('CQFRAME DL1ABC 2300')
    threading.Thread(target=cq,daemon=True).start()
    buf=b''
    while True:
        try: b=c.recv(1024)
        except: break
        if not b: break
        buf+=b
        while b'\r' in buf:
            line,buf=buf.split(b'\r',1); line=line.decode()
            L('< '+line)
            w=line.split()
            if not w: continue
            if w[0]=='VERSION': out('VERSION 4.8.7 (simulé)'); continue
            out('OK')
            if w[0]=='CONNECT':
                def go(a=w[1],b=w[2]):
                    tx(); time.sleep(0.5); out(f'CONNECTED {a} {b} 2300'); st['link']=b
                    time.sleep(0.5); d.sendall(f'{a} DE {b} BONJOUR, Êtes-vous là ? Opérateur José\r'.encode()); out('SN -2.0')
                threading.Thread(target=go,daemon=True).start()
            elif w[0] in('DISCONNECT','ABORT'):
                if st['link']: st['link']=None; out('DISCONNECTED')
            elif w[0]=='CQFRAME': tx()
    L('client parti')
