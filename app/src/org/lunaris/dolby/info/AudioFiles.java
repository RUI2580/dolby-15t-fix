package org.lunaris.dolby.info;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/** 从“开着的音频文件”里挑出正在放的那个。不依赖安卓类，可以在电脑上测试。 */
public final class AudioFiles {
    private AudioFiles() {}

    public static final class Entry {
        public int pid, fd;
        public long inode, size, pos;
        String key() { return pid + " " + fd + " " + inode; }
    }

    /** 每行：进程 描述符 编号 大小 读到哪里 */
    public static List<Entry> parse(String text) {
        List<Entry> out = new ArrayList<>();
        for (String line : text.split("\n")) {
            String[] f = line.trim().split(" ");
            if (f.length != 5) continue;
            try {
                Entry e = new Entry();
                e.pid = Integer.parseInt(f[0]);
                e.fd = Integer.parseInt(f[1]);
                e.inode = Long.parseLong(f[2]);
                e.size = Long.parseLong(f[3]);
                e.pos = Long.parseLong(f[4]);
                out.add(e);
            } catch (NumberFormatException ignored) { }
        }
        return out;
    }

    /**
     * 在往前读的（按 进程+描述符+inode 对上次的记录）优先：应用和系统播放服务的合在一起看，
     * 恰好一个不同的 inode 在动就是它（同一文件开了几个描述符只算一个）。都没动时，
     * 系统播放服务开着的优先于应用自己的——但哪边不止一个不同的 inode 都不猜，
     * 绝不退回到上次的选择，也不拿应用那堆读完不动的旧文件凑数。
     *
     * @param app       播放应用的进程号
     * @param systemPid 系统播放服务的进程号（拆轨记录第一行的那个）；<=0 表示不许借用。
     *                  只看这个进程开的，别的 mediaextractor 进程的不碰。
     */
    public static Entry pick(List<Entry> now, List<Entry> before, int app, int systemPid) {
        List<Entry> mine = new ArrayList<>(), sys = new ArrayList<>();
        for (Entry e : now) {
            if (e.pid == app) mine.add(e);
            else if (systemPid > 0 && e.pid == systemPid) sys.add(e);
        }
        // 在动的优先（应用和系统的混在一起看）：恰好一个不同的 inode 在往前读就是它，几个都在动不猜
        Set<Long> moved = new HashSet<>();
        for (Entry e : mine) if (moving(e, before)) moved.add(e.inode);
        for (Entry e : sys) if (moving(e, before)) moved.add(e.inode);
        if (moved.size() == 1) {
            long want = moved.iterator().next();
            for (Entry e : mine) if (e.inode == want) return e;
            for (Entry e : sys) if (e.inode == want) return e;
            return null;
        }
        if (moved.size() > 1) return null;
        // 都没动：系统播放服务还开着文件时只看它的（应用自己那堆往往是读完不动的旧文件，
        // 系统的说不清也绝不退回应用那堆静态的）；系统没开才看应用自己的；都不唯一不猜
        if (!sys.isEmpty()) return single(sys);
        return single(mine);
    }

    private static boolean moving(Entry e, List<Entry> before) {
        for (Entry b : before) {
            if (b.key().equals(e.key())) return b.pos != e.pos;
        }
        return false;
    }

    private static Entry single(List<Entry> l) {
        Set<Long> inodes = new HashSet<>();
        for (Entry e : l) inodes.add(e.inode);
        return inodes.size() == 1 && !l.isEmpty() ? l.get(0) : null;
    }
}
