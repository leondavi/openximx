#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: David Leon
"""Independent hand encoder for the worked examples of spec chapter 8 (§8.10).

It builds each instruction word from the field layout of §8.2.2 only, and
prints the four words and the 16 bytes in file order. Run: python3 spec/tools/enc-examples.py
"""
import struct
K = dict(none=0, reg=1, pred=2, sreg=3, lit=4, mem=5, vec=6)
def enc(opc, sub=0, ty=0, rnd=0, guard=None, vn=0, mem=0, slots=(), lit=0):
    g, gn, gp = (0, 0, 0) if guard is None else (1, int(guard[1]), guard[0])
    w0 = opc | sub << 8 | ty << 16 | rnd << 20 | g << 23 | gn << 24 | gp << 25 | vn << 28
    ks = [0]*5; fs = [0]*5
    for i, (k, f) in enumerate(slots):
        ks[i] = K[k]; fs[i] = f
    w1 = mem | ks[0] << 8 | ks[1] << 11 | ks[2] << 14 | ks[3] << 17 | ks[4] << 20 | fs[4] << 23
    w2 = fs[0] | fs[1] << 8 | fs[2] << 16 | fs[3] << 24
    return (w0, w1, w2, lit & 0xFFFFFFFF)
def show(t, w):
    print(f"{t}\n  w0=0x{w[0]:08X} w1=0x{w[1]:08X} w2=0x{w[2]:08X} w3=0x{w[3]:08X}\n  bytes: " +
          "  ".join(" ".join(f"{b:02X}" for b in struct.pack('<I', x)) for x in w))
show("1 add.s32 r3, r1, r2", enc(0x04, ty=1, slots=[("reg",3),("reg",1),("reg",2)]))
show("2 @!p1 ld.global.acquire.wg.u32 r5, [r2+16]", enc(0x30, guard=(1,True), mem=0x01|2<<3, slots=[("reg",5),("mem",2)], lit=16))
show("3 bra", enc(0x40, lit=-6)); show("3g @p0 bra", enc(0x40, guard=(0,False), lit=-6))
show("4 fma.f32 r0, r1, 2.0, 3.0", enc(0x08, ty=2, slots=[("reg",0),("reg",1),("lit",0xFF),("lit",0)], lit=0x40000000))
show("6 cvt.rni.s32.f32 r2, r1", enc(0x03, sub=2, ty=1, rnd=2, slots=[("reg",2),("reg",1)]))
show("7 sgvote.ballot.b64 {r4, r5}, p1", enc(0x58, sub=2, ty=12, slots=[("vec",4),("pred",1)]))
show("8 tmac.m8n8k8.f32.f16 {r8, r9}, r0, r1, {r8, r9}", enc(0x5C, sub=0|8<<1, ty=2, slots=[("vec",8),("vec",0),("vec",1),("vec",8)], lit=0x01000001))
show("8b tmac.m8n8k8.f32.bf16 ...", enc(0x5C, sub=0|9<<1, ty=2, slots=[("vec",8),("vec",0),("vec",1),("vec",8)], lit=0x01000001))
show("9 barrier.wait.dev 1", enc(0x48, sub=1, slots=[("none",0),("lit",0xFF)], lit=1))
show("10 st.global.v4.f32 [r8-4], {r4..r7}", enc(0x31, ty=2, vn=2, slots=[("none",0),("mem",8),("vec",4)], lit=-4))
show("11 sel.u32 r3, 1, 0, !p2 (pool[0]=0)", enc(0x02, slots=[("reg",3),("lit",0xFF),("lit",0),("pred",2|8)], lit=1))
