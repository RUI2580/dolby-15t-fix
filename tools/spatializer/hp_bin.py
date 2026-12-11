"""OPLUS 空间音频耳机参数文件（/odm/etc/spatializer/HP_*.bin，56280 字节）读取和改写。

文件是按固定偏移存放的 float32 / int32 参数表，没有校验。字段含义来自 libOplusSpatializerAidl_DKY.so /
liboplus_audiox.so 的反汇编，以及 HP_MUSIC 和 HP_MOVIE 的差异；“已核对”的是数值，
后级音效链开关的含义只核对了数值，没有逐个在反汇编里证实，所以单独放在 clean 一档里，A/B 时分开听。

用法：
  python hp_bin.py show HP_MUSIC_BLUETOOTH.bin
  python hp_bin.py make HP_MUSIC_BLUETOOTH.bin 输出目录      # 生成全部试听版本
"""
import os
import struct
import sys

SIZE = 56280

# 名字: (偏移, 类型 f=float32 i=int32, 说明)
FIELDS = {
    'in_gain':   (0x0000, 'f', '输入总增益，4096 = 0 dB'),
    'gain_FL':   (0x0008, 'f', '前左输入增益，16384 = 0 dB（音乐档 +1.5 dB）'),
    'gain_FR':   (0x000c, 'f', '前右输入增益'),
    'gain_FC':   (0x0010, 'f', '中置输入增益（音乐档 -1.0 dB）'),
    'hrir_en':   (0x01b4, 'f', '直达声 HRIR 开关'),
    'brir_en':   (0x01b8, 'f', '早期反射 BRIR 开关'),
    'brir_wet':  (0x01c0, 'f', '早期反射湿声增益，16384 = 1.0（音乐 8192，电影 13926）'),
    'fdn_wet':   (0x01dc, 'f', '后期混响湿声增益（音乐 0.5，电影 0.85）'),
    'fdn_en':    (0x024c, 'f', '后期混响开关'),
    'fdn_level': (0x0250, 'f', '后期混响基准电平 dB'),
    'vocal':     (0x03a4, 'f', '人声处理开关'),
    'vocal_xtc': (0x03a8, 'f', '人声串扰处理开关'),
    'mbdrc':     (0x083c, 'f', '多段动态压缩开关（未在反汇编里证实）'),
    'hybriddrc': (0x0fc8, 'f', '混合压缩/限幅开关（未证实）'),
    'dymeq':     (0x554c, 'f', '动态 EQ（未证实；原值 2.0）'),
    'syseq2':    (0x8098, 'i', '后级系统 EQ 开关（未证实；音乐档是 int 1）'),
    'dialog':    (0xc4ac, 'f', '对白增强开关（电影档开）'),
}
# 7.1.4 虚拟音箱：12 组 (方位, 仰角, 距离, 0)，从 0x00f0 起
SPK714 = 0x00f0


def get(d, name):
    o, t, _ = FIELDS[name]
    return struct.unpack_from('<' + t, d, o)[0]


def put(d, name, v):
    o, t, _ = FIELDS[name]
    struct.pack_into('<' + t, d, o, int(v) if t == 'i' else float(v))


# 试听版本：每版只改一类东西，方便分辨是哪一项起作用
VARIANTS = {
    'stock':   {},
    'flatgain': {'gain_FL': 16384, 'gain_FR': 16384, 'gain_FC': 16384},
    'lessroom': {'brir_wet': 4096, 'fdn_wet': 0.2},
    'nolate':   {'fdn_en': 0},
    'clean':    {'mbdrc': 0, 'hybriddrc': 0, 'dymeq': 0, 'syseq2': 0},
    'clean_lessroom': {'mbdrc': 0, 'hybriddrc': 0, 'dymeq': 0, 'syseq2': 0,
                       'brir_wet': 4096, 'fdn_wet': 0.2,
                       'gain_FL': 16384, 'gain_FR': 16384, 'gain_FC': 16384},
}


def show(d):
    for n, (o, t, note) in FIELDS.items():
        print(f'{n:10} 0x{o:04x} {get(d, n):>12.4f}  {note}')
    names = 'FL FR FC BL BR SL SR TFL TFR TBL TBR 12'.split()
    for k, nm in enumerate(names):
        az, el, dist, _ = struct.unpack_from('<4f', d, SPK714 + 16 * k)
        print(f'  {nm:4} 方位 {az:6.1f}  仰角 {el:5.1f}  距离 {dist}')


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    d = bytearray(open(sys.argv[2], 'rb').read())
    if len(d) != SIZE:
        sys.exit(f'大小不对：{len(d)}，应为 {SIZE}')
    if sys.argv[1] == 'show':
        show(d)
    elif sys.argv[1] == 'make':
        out = sys.argv[3]
        os.makedirs(out, exist_ok=True)
        for name, changes in VARIANTS.items():
            v = bytearray(d)
            for k, val in changes.items():
                put(v, k, val)
            assert len(v) == SIZE
            open(os.path.join(out, name + '.bin'), 'wb').write(v)
            print(name, changes or '（原样）')
    else:
        sys.exit(__doc__)


if __name__ == '__main__':
    main()
