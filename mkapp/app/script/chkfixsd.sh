#!/bin/sh

source /mnt/app/app/record/record-env.sh
/mnt/app/app/record/gogglecmd -rec quit
/mnt/app/app/record/gogglecmd -sds quit
# Wait for the old recorder and sdstat to exit: a new one started while the
# old one is alive quits as "already running" and leaves DVR without a recorder.
n=0
while pidof record >/dev/null || pidof sdstat >/dev/null; do
    [ "$n" -lt 15 ] || break
    sleep 1
    n=$((n + 1))
done

echo "Umounting SD Card"
mounted() {
    grep -q ' /mnt/extsd ' /proc/mounts
}

# A recorder that was being restarted after a crash missed the request to quit
# and still uses the card, so ask again before giving up.
n=0
while ! umount /mnt/extsd && mounted && [ "$n" -lt 5 ]; do
    /mnt/app/app/record/gogglecmd -rec quit
    sleep 2
    n=$((n + 1))
done
if ! mounted; then
    echo "Umounting SD Card: SUCCESS"
else
    echo "Umounting SD Card: FAILURE"
fi

BLKDEV=/dev/mmcblk0p1
if [ ! -b "$BLKDEV" ]; then
    BLKDEV=/dev/mmcblk0
fi

rm -f /tmp/fsck.result
if mounted; then
    # Repairing a card that is in use damages it.
    echo "card is still in use, not repaired" > /tmp/fsck.log
    RESULT=8
else
    /bin/fsck.fat -y "$BLKDEV" > /tmp/fsck.log 2>&1
    RESULT=$?
fi
echo "fsck result: $RESULT" >> /tmp/fsck.log
echo $RESULT > /tmp/fsck.result

echo "Mounting SD Card"
if mounted || mount "$BLKDEV" /mnt/extsd; then
    echo "Mounting SD Card: SUCCESS"
else
    echo "Mounting SD Card: FAILURE"
fi
sleep 1

/mnt/app/script/run_record.sh &
/mnt/app/app/record/sdstat &
