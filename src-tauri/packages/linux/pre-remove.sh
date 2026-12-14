#!/bin/bash
/usr/bin/jing-service-uninstall

. /etc/os-release

if [ "$ID" = "deepin" ]; then
    if [ -f "/usr/share/applications/jing.desktop" ]; then
        echo "Removing deepin desktop file"
        rm -vf "/usr/share/applications/jing.desktop"
    fi
fi

