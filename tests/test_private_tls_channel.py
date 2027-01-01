# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Runs the participant's real TLS adapter against real OpenSSL.

Only EMP's plain socket classes are replaced, by the few lines in STUB: the EMP sources are not in
this repository. Nothing here covers the private computation.
"""
import hashlib
import importlib.util
import os
from pathlib import Path
import shutil
import socket
import ssl
import subprocess
import tempfile
import unittest

HEADER = Path(__file__).resolve().parents[1] / 'native/private_alignment_probe'

STUB = r'''
#pragma once
#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sys/socket.h>
#include <unistd.h>
#include <algorithm>
#include <cstdint>
#include <stdexcept>
#include <string>
#include <vector>
namespace emp {
template <typename T> struct IOChannel {
    void send_data(const void *data, size_t length) { static_cast<T *>(this)->send_data_internal(data, length); }
    void recv_data(void *data, size_t length) { static_cast<T *>(this)->recv_data_internal(data, length); }
};
struct NetIO {
    bool is_server; std::string addr; int port, consocket = -1;
    NetIO(const char *address, int port, bool = false) : is_server(!address), addr(address ? address : ""), port(port) {
        sockaddr_in end{}; end.sin_family = AF_INET; end.sin_port = htons(port); end.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        for (int attempt = 0; attempt < 500; ++attempt) {
            int fd = socket(AF_INET, SOCK_STREAM, 0), one = 1;
            if (is_server) {
                setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
                if (bind(fd, (sockaddr *)&end, sizeof(end)) || listen(fd, 1)) throw std::runtime_error("stub listener");
                consocket = accept(fd, nullptr, nullptr); close(fd); return;
            }
            if (connect(fd, (sockaddr *)&end, sizeof(end)) == 0) { consocket = fd; return; }
            close(fd); usleep(10000);
        }
        throw std::runtime_error("stub connect");
    }
    ~NetIO() { if (consocket >= 0) close(consocket); }
};
}
'''

PROGRAM = r'''
#include "tls_io.h"
#include <iostream>
int main(int argc, char **argv) try {
    if (argc != 9) return 2;
    alarm(20);
    const int role = std::stoi(argv[1]), port = std::stoi(argv[2]);
    const char *address = role == 1 ? nullptr : "127.0.0.1";
    emp::NetIO transport(address, port);
    TlsIO io(transport, argv[3], argv[4], argv[5], argv[6], std::string(32, argv[7][0]), std::string(32, argv[8][0]), role);
    TlsIO second(address, port + 1, true);
    for (TlsIO *channel : {&io, &second}) {
        unsigned char value = role, received = 0;
        channel->send_data(&value, 1); channel->recv_data(&received, 1);
        if (received != 3 - role) return 3;
    }
    std::cout << "CHANNELS_OK" << std::endl;
    return 0;
} catch (const std::exception &error) { std::cerr << error.what() << std::endl; return 1; }
'''


def openssl_prefixes():
    """Installed OpenSSL releases that have the hybrid group. TRACEWEAVE_OPENSSL_PREFIX adds one."""
    candidates = [os.environ.get('TRACEWEAVE_OPENSSL_PREFIX'), '/opt/homebrew/opt/openssl@3.5', '/opt/homebrew/opt/openssl@3',
                  '/usr/local/opt/openssl@3', '/usr']
    found = {}
    for prefix in filter(None, candidates):
        program, header = Path(prefix, 'bin/openssl'), Path(prefix, 'include/openssl/ssl.h')
        if program.is_file() and header.is_file():
            groups = subprocess.run([str(program), 'list', '-tls1_3', '-tls-groups'], capture_output=True, text=True).stdout
            if 'X25519MLKEM768' in groups:
                found.setdefault(subprocess.check_output([str(program), 'version'], text=True), Path(prefix))
    return list(found.values())


@unittest.skipUnless(shutil.which('c++') and openssl_prefixes(), 'needs a C++ compiler and OpenSSL 3.5 or newer')
class TestPrivateTlsChannel(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temporary = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.temporary.cleanup)
        cls.root = Path(cls.temporary.name)
        cls.prefixes = openssl_prefixes()
        stub = cls.root / 'emp-tool/emp-tool.h'
        stub.parent.mkdir()
        stub.write_text(STUB)
        cls.root.joinpath('program.cpp').write_text(PROGRAM)
        cls.programs = []
        for number, prefix in enumerate(cls.prefixes):
            program = cls.root / f'program{number}'
            subprocess.run(['c++', '-std=c++11', '-I' + str(cls.root), '-I' + str(HEADER), f'-I{prefix}/include',
                            str(cls.root / 'program.cpp'), f'-L{prefix}/lib', f'-Wl,-rpath,{prefix}/lib',
                            '-lssl', '-lcrypto', '-o', str(program)], check=True, capture_output=True)
            cls.programs.append(program)
        cls.openssl = str(cls.prefixes[0] / 'bin/openssl')
        for name, algorithm in (('1', ['mldsa65']), ('2', ['mldsa65']), ('stranger', ['mldsa65']),
                                ('weaker', ['mldsa44']), ('classical', ['ec', '-pkeyopt', 'ec_paramgen_curve:P-256'])):
            subprocess.run([cls.openssl, 'req', '-x509', '-newkey', *algorithm, '-nodes', '-days', '2', '-subj', '/CN=synthetic',
                            '-keyout', str(cls.root / f'{name}.key'), '-out', str(cls.root / f'{name}.pem')],
                           check=True, capture_output=True)

    def port(self):
        while True:
            with socket.socket() as first, socket.socket() as second:
                first.bind(('127.0.0.1', 0))
                number = first.getsockname()[1]
                try:
                    second.bind(('127.0.0.1', number + 1))
                    return number
                except (OSError, OverflowError):
                    continue

    def command(self, role, port, own, peer, program=0, pin=None, session='s', circuit='c'):
        certificate = (self.root / f'{peer}.pem').read_text()
        pin = pin or hashlib.sha256(ssl.PEM_cert_to_DER_cert(certificate)).hexdigest()
        return [str(self.programs[program]), str(role), str(port), *(str(self.root / name) for name in
                (f'{own}.pem', f'{own}.key', f'{peer}.pem')), pin, session, circuit]

    def run_pair(self, first, second):
        children = [subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
                    for command in (first, second)]
        return [(child.communicate(timeout=30), child.returncode) for child in children]

    def refused(self, results, reason):
        self.assertTrue(all(code != 0 and 'CHANNELS_OK' not in out for (out, _), code in results), results)
        self.assertTrue(any(reason in error for (_, error), _ in results), results)

    def test_hybrid_channels_between_all_supported_releases(self):
        for first in range(len(self.programs)):
            for second in range(len(self.programs)):
                with self.subTest(first=self.prefixes[first], second=self.prefixes[second]):
                    port = self.port()
                    for (out, error), code in self.run_pair(self.command(1, port, '1', '2', first),
                                                            self.command(2, port, '2', '1', second)):
                        self.assertEqual((code, out), (0, 'CHANNELS_OK\n'), error)

    def test_wrong_identities_are_refused(self):
        for case, second, reason in (
                ('pin', dict(own='2', peer='1', pin='0' * 64), 'certificate pin rejected'),
                ('stranger', dict(own='stranger', peer='1'), 'TLS handshake rejected'),
                ('classical certificate', dict(own='classical', peer='1'), 'ML-DSA-65 certificate required'),
                ('smaller parameter set', dict(own='weaker', peer='1'), 'ML-DSA-65 certificate required'),
                ('session', dict(own='2', peer='1', session='x'), 'channel binding rejected'),
                ('circuit', dict(own='2', peer='1', circuit='x'), 'channel binding rejected')):
            with self.subTest(case=case):
                port = self.port()
                # The first side uses the certificate it was given, so a bad one is refused by both.
                peer = second['own'] if second['own'] in ('classical', 'weaker') else '2'
                self.refused(self.run_pair(self.command(1, port, '1', peer), self.command(2, port, **second)), reason)

    def against_openssl(self, *options, identity='2'):
        """The adapter as server, the openssl program as a peer that breaks one rule."""
        port = self.port()
        server = subprocess.Popen(self.command(1, port, '1', identity), stdin=subprocess.DEVNULL,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        for _ in range(100):
            client = subprocess.run([self.openssl, 's_client', '-connect', f'127.0.0.1:{port}', '-CAfile', str(self.root / '1.pem'),
                                     '-cert', str(self.root / f'{identity}.pem'), '-key', str(self.root / f'{identity}.key'),
                                     *options], input='', capture_output=True, text=True, timeout=20)
            if 'refused' not in client.stderr.lower() or server.poll() is not None:
                break
        out, error = server.communicate(timeout=30)
        self.assertNotIn('CHANNELS_OK', out)
        self.assertEqual(server.returncode, 1, error)
        return error

    def test_downgrades_are_refused(self):
        # Control: with the right group and identity the peer gets past the handshake.
        self.assertNotIn('handshake rejected', self.against_openssl('-groups', 'X25519MLKEM768'))
        for case, options in (('classical group', ('-groups', 'X25519')),
                              ('other hybrid group', ('-groups', 'SecP256r1MLKEM768')),
                              ('TLS 1.2', ('-tls1_2',))):
            with self.subTest(case=case):
                self.assertIn('handshake rejected', self.against_openssl(*options))
        with self.subTest(case='classical certificate'):
            self.assertIn('handshake rejected', self.against_openssl('-groups', 'X25519MLKEM768', identity='classical'))

    def test_altered_protocol_frames_are_refused(self):
        spec = importlib.util.spec_from_file_location('tls_binding', HEADER / 'verify_tls_binding.py')
        binding = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(binding)
        port = self.port()
        with self.assertRaisesRegex(Exception, 'peer was not accepted'):  # an unknown identity gets no frame
            binding.altered_frame(self.openssl, self.command(1, port, '1', 'stranger'), self.root, port, 8, 2)
        for case, offset, value in binding.FRAME_CASES:
            with self.subTest(case=case):
                port = self.port()
                code, out, error = binding.altered_frame(self.openssl, self.command(1, port, '1', '2'), self.root, port, offset, value)
                self.assertEqual((code, out), (1, b''), error)
                self.assertIn(b'channel binding rejected', error)


if __name__ == '__main__':
    unittest.main()
