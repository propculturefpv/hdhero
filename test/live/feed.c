// Plays a clip into the live stream's shared memory, the way the recorder does:
// only while a client wants it, from its first key frame, 30 frames a second.
//   feed quit      ask the server to stop, as the app would
//   feed wanted    does a client want the picture
//   feed CLIP [restart]    CLIP: frames of [kind u8][length u32][bytes], see make_clips.py
//                  restart: end and start again after 60 pictures, once
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ipc.h>
#include <sys/msg.h>
#include <sys/shm.h>
#include <time.h>
#include <unistd.h>

enum { SLOTS = 56, SLOT = 10240, HEADS = 2, DATA = HEADS + 2 * SLOTS * 16, TOTAL = DATA + SLOTS * (SLOT + 1024) };

static volatile uint8_t *ring;
static int next;

static void add(const uint8_t *data, uint32_t length, int kind, uint32_t ms) {
    for (uint32_t at = 0; at < length;) {
        uint32_t size = length - at < SLOT ? length - at : SLOT;
        volatile uint8_t *head = ring + HEADS + next * 16;
        while (!head[0]) { // The recorder would drop frames here. A test wants them all.
            if (!ring[0]) return;
            usleep(500);
        }
        memcpy((void *)(ring + DATA + next * SLOT), data + at, size);
        head[1] = kind;
        head[2] = 1;
        head[3] = (at + size == length ? 2 : 0) + (at ? 0 : at + size == length ? 1 : 0);
        if (at && at + size < length) head[3] = 1;
        uint64_t time = ms;
        memcpy((void *)(head + 4), &time, 8);
        memcpy((void *)(head + 12), &size, 4);
        __sync_synchronize();
        head[0] = 0;
        next = (next + 1) % SLOTS;
        at += size;
    }
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    if (!strcmp(argv[1], "quit")) {
        struct {
            long type, command;
        } quit = {3, 1};
        int queue = msgget(0x5682, 0);
        return msgsnd(queue, &quit, sizeof quit - sizeof quit.type, 0) ? perror("quit"), 1 : 0;
    }
    if (!strcmp(argv[1], "wanted")) {
        int id = shmget(0x568066, 0, 0);
        uint8_t *memory = shmat(id, NULL, 0);
        return memory == (void *)-1 ? puts("no memory") : puts(memory[0] ? "yes" : "no"), 0;
    }
    FILE *file = fopen(argv[1], "rb");
    if (!file) return puts("no clip"), 1;
    static uint8_t clip[8 << 20];
    size_t size = fread(clip, 1, sizeof clip, file);
    int left = argc > 2 && !strcmp(argv[2], "restart") ? 60 : -1;
    int id = -1;
    for (;;) {
        if (id == -1 || !left) {
            if (!left--) { // As the recorder does at its end.
                shmctl(id, IPC_RMID, NULL);
                shmdt((void *)ring);
                puts("restart");
                fflush(stdout);
                sleep(1);
            }
            id = shmget(0x568066, TOTAL, IPC_CREAT | 0644);
            ring = shmat(id, NULL, 0);
            if (ring == (void *)-1) return puts("no shared memory"), 1;
            ring[0] = ring[1] = 0;
        }
        for (int i = 0; i < 2 * SLOTS; i++) ring[HEADS + i * 16] = 1;
        next = 0;
        while (!ring[0]) usleep(20000);
        puts("client");
        fflush(stdout);
        uint32_t ms = 0;
        for (size_t at = 0; ring[0] && left; at = 0) {
            while (at < size && ring[0] && left) {
                uint32_t length;
                memcpy(&length, clip + at + 1, 4);
                add(clip + at + 5, length, clip[at], ms);
                if (clip[at] != 4) { // Stream headers go with the picture after them.
                    usleep(30000);
                    ms += 33;
                    if (left > 0) left--;
                }
                at += 5 + length;
            }
        }
        puts("no client");
        fflush(stdout);
    }
}
