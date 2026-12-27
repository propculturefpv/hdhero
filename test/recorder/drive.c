// Plays the app's part: commands to the recorder, and a live stream client.
//   drive say N                     an old one-word command
//   drive ask COMMAND [CONFIG]      a request with an answer
//   drive watch SECONDS FILE        read the live stream
#include <log/record_control.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ipc.h>
#include <sys/msg.h>
#include <sys/shm.h>
#include <time.h>
#include <unistd.h>

static int watch(int seconds, const char *path) {
    int id = shmget(0x568066, 0, 0);
    volatile unsigned char *ring = shmat(id, NULL, 0);
    if (id < 0 || ring == (void *)-1) return puts("no shared memory"), 1;
    FILE *out = fopen(path, "w");
    ring[0] = 1;
    int slot = 0;
    for (int i = 0; i < seconds * 500; i++, usleep(2000)) {
        for (volatile unsigned char *head = ring + 2 + slot * 16; !head[0]; head = ring + 2 + slot * 16) {
            unsigned length = head[12] | head[13] << 8, sum = 0;
            const unsigned char *data = (const unsigned char *)ring + 2 + 2 * 56 * 16 + slot * 10240;
            for (unsigned k = 0; k < length; k++) sum = sum * 31 + data[k];
            fprintf(out, "kind=%d media=%d part=%d ms=%u length=%u sum=%08x\n", head[1], head[2], head[3],
                    head[4] | head[5] << 8 | head[6] << 16, length, sum);
            head[0] = 1;
            slot = (slot + 1) % 56;
        }
    }
    ring[0] = 0;
    return fclose(out);
}

int main(int argc, char **argv) {
    if (argc > 2 && !strcmp(argv[1], "say")) {
        struct { long type, command; } message = {1, atoi(argv[2])};
        return msgsnd(msgget(0x5680, 0666), &message, sizeof message.command, 0) != 0;
    }
    if (argc > 3 && !strcmp(argv[1], "watch")) return watch(atoi(argv[2]), argv[3]);
    if (argc < 3 || strcmp(argv[1], "ask")) return 2;
    // The config folder is named after the process that asks: the shell.
    record_control_request_t request = {
        .type = RECORD_CONTROL_TYPE, .magic = RECORD_CONTROL_MAGIC, .owner = getppid(), .cookie = 77, .sequence = 1, .command = atoi(argv[2]), .trace_enabled = 1};
    if (argc > 3) snprintf(request.config, sizeof request.config, "%s", argv[3]);
    record_control_reply_t reply;
    int queue = record_control_open(false);
    if (record_control_send(queue, &request) < 0) return printf("not sent: %s\n", strerror(errno)), 1;
    for (int i = 0; i < 1000; i++, usleep(10000)) {
        if (record_control_ack(queue, &request, &reply) > 0)
            return printf("command %u: error=%d recording=%d\n", reply.command, reply.error, reply.recording), 0;
    }
    return puts("no answer"), 1;
}
