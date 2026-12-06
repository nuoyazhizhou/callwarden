# -*- coding: utf-8 -*-
"""验证 19.4 token 的 sha256 是否匹配 governance.db 当前 active executor 租约。"""
import hashlib

TOKEN = "e4b3ab2513bbdb30ec2e94b4458b20320df9e6e3cec2dba7b48a8e27c0d23345"
print("sha256:", hashlib.sha256(TOKEN.encode()).hexdigest())
print("target: 583a1f025141649e8a546b4884b5b40ab168b7389adca238fc8017287a200503")
