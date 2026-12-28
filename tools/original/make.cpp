// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

// Makes the clips the tests read: `make <pack>`. The motion is made up. Every way ACL 2.1 stores a clip is there.
#include <acl/compression/compress.h>
#include <acl/core/ansi_allocator.h>
#include <acl/core/compressed_database.h>
#include <acl/core/compressed_tracks.h>
#include <acl/core/hash.h>
#include <acl/compression/transform_error_metrics.h>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

using namespace acl;

namespace {
ansi_allocator heap;

constexpr uint32_t word = 4;

// A buffer of tracks begins with its size and its hash, and has these further on. Offsets in it count from the end of its
// header.
constexpr uint32_t hash_at = word, sealed = 2 * word, version_at = 12, flags_at = 28, header_size = 32;
constexpr uint32_t has_database = 1 << 8;
constexpr uint32_t database_tag = 0xac11db01;

// How a component that is a whole float is marked: in transforms, in those of version 8, and as a rate of floats.
constexpr uint8_t whole_mark = 31, whole_mark_8 = 32, whole_rate = 24;

// The original can read this far past the end of a buffer.
constexpr size_t past_the_end = 15;

struct part { const void* data; uint32_t size; };
std::vector<uint8_t> pack = { 'P', 'A', 'C', 'K', 0, 0, 0, 0 };

void put(const std::string& name, part transforms, part floats, part database = {}, part bulk = {}) {
	const auto number = [](uint32_t n) { const uint8_t* b = reinterpret_cast<const uint8_t*>(&n); pack.insert(pack.end(), b, b + word); };
	const part parts[] = { transforms, floats, database, bulk };
	for (const part& p : parts) number(p.size);
	number(uint32_t(name.size()));
	pack.insert(pack.end(), name.begin(), name.end());
	// Each at a multiple of 16, where the original wants its buffers.
	for (const part& p : parts) {
		pack.resize((pack.size() + 15) & ~size_t(15));
		const uint8_t* data = static_cast<const uint8_t*>(p.data);
		pack.insert(pack.end(), data, data + p.size);
	}
	// The count of clips, which stay fewer than a byte holds.
	++pack[word];
}

void check(const error_result& result) {
	if (result.any()) { std::fprintf(stderr, "%s\n", result.c_str()); std::exit(1); }
}

part of(const compressed_tracks* tracks) { return { tracks, tracks->get_size() }; }

constexpr float two_pi = 6.2831853F;

// Bone 0 is at rest, bone 1 holds still elsewhere, and the rest move: one a long way, one hardly at all, one only at first.
// A clip to add to another has scales around zero, and `exact` leaves a bone in seven no room for error.
track_array_qvvf bones(uint32_t count, uint32_t samples, bool scaled, bool loops = false, bool added = false, bool exact = false) {
	track_array_qvvf tracks(heap, count);
	for (uint32_t bone = 0; bone < count; ++bone) {
		track_desc_transformf desc;
		desc.output_index = bone;
		desc.parent_index = bone == 0 ? k_invalid_track_index : bone - 1;
		if (exact && bone % 7 == 5) { desc.precision = 0.0F; desc.shell_distance = 1.0e5F; }
		if (added) desc.default_value.scale = rtm::vector_zero();
		track_qvvf track = track_qvvf::make_reserve(desc, heap, samples, 30.0F);
		for (uint32_t n = 0; n < samples; ++n) {
			const float turn = samples > 1 ? float(n) / float(samples - 1) * two_pi : 1.0F, own = float(bone) * 0.7F;
			const bool settled = bone == 4 && n > samples / 3 && !loops;
			const float reach = bone == 0 ? 0.0F : bone == 3 ? 0.002F : settled ? 0.4F : 1.0F;
			const float phase = bone == 1 || settled ? 1.0F : turn;
			const rtm::vector4f axis = rtm::vector_normalize3(rtm::vector_set(std::sin(own), std::cos(own), 0.5F, 0.0F));
			const rtm::quatf rotation = rtm::quat_from_axis_angle(axis, std::sin(phase + own) * reach);
			const float far = bone == 2 ? 5000.0F : 3.0F;
			const bool moves = bone % 3 != 1 || bone == 1;
			const rtm::vector4f translation = moves ? rtm::vector_set(std::sin(phase) * far * reach, std::cos(phase * 2.0F + own) * reach, own * reach, 0.0F) : rtm::vector_zero();
			const float one = added ? 0.0F : 1.0F;
			const float size = scaled && bone % 4 == 2 ? one + std::sin(phase + own) * 0.3F : scaled && bone == 1 ? one + 0.5F : one;
			track[n] = rtm::qvv_set(rotation, translation, rtm::vector_set(size, size * size, one, 0.0F));
		}
		tracks[bone] = std::move(track);
	}
	return tracks;
}

compressed_tracks* compress(const track_array_qvvf& tracks, const compression_settings& settings) {
	output_stats stats;
	compressed_tracks* result = nullptr;
	check(compress_track_list(heap, tracks, settings, result, stats));
	return result;
}

// Every bone rests where its skeleton has it, above its parent, and only the last one moves.
track_array_qvvf standing() {
	track_array_qvvf tracks(heap, 3);
	for (uint32_t bone = 0; bone < 3; ++bone) {
		track_desc_transformf desc;
		desc.output_index = bone;
		desc.parent_index = bone == 0 ? k_invalid_track_index : bone - 1;
		desc.default_value.translation = rtm::vector_set(0.0F, 7.0F, 0.0F, 0.0F);
		track_qvvf track = track_qvvf::make_reserve(desc, heap, 20, 30.0F);
		for (uint32_t n = 0; n < 20; ++n)
			track[n] = rtm::qvv_set(rtm::quat_identity(), rtm::vector_set(0.0F, 7.0F + (bone == 2 ? float(n) * 0.1F : 0.0F), 0.0F, 0.0F), rtm::vector_set(1.0F));
		tracks[bone] = std::move(track);
	}
	return tracks;
}

template<class type>
void append(std::vector<uint8_t>& to, type value) {
	const uint8_t* bytes = reinterpret_cast<const uint8_t*>(&value);
	to.insert(to.end(), bytes, bytes + sizeof(type));
}

template<class type>
void set(std::vector<uint8_t>& to, size_t at, type value) { std::memcpy(to.data() + at, &value, sizeof(type)); }

void align(std::vector<uint8_t>& to, size_t by) { while (to.size() % by != 0) to.push_back(0); }

// Bits, the first in the highest of the first byte.
struct bit_writer {
	std::vector<uint8_t> bytes;
	size_t count = 0;
	void copy(const uint8_t* from, size_t at, size_t bits) {
		for (size_t n = at; n < at + bits; ++n, ++count) {
			if (count % 8 == 0) bytes.push_back(0);
			bytes.back() |= uint8_t((from[n / 8] >> (7 - n % 8) & 1) << (7 - count % 8));
		}
	}
};

// The first eight bytes are the size and the hash of the rest.
void seal(std::vector<uint8_t>& buffer) {
	set(buffer, 0, uint32_t(buffer.size()));
	set(buffer, hash_at, hash32(buffer.data() + sealed, buffer.size() - sealed));
}

// ACL 2.1's own first version, 8, marks a whole float with 32 bits, where 10 has 31.
void as_version_8(const char* name, const compressed_tracks& tracks) {
	std::vector<uint8_t> clip(reinterpret_cast<const uint8_t*>(&tracks), reinterpret_cast<const uint8_t*>(&tracks) + tracks.get_size());
	uint32_t fields[13];
	std::memcpy(fields, clip.data() + header_size, sizeof(fields));
	const uint32_t segments = fields[0], formats = fields[1], headers = fields[9];
	// The last of a segment's four words says where its formats are.
	const uint32_t segment_row = 4 * word, data_at = 3 * word;
	set(clip, version_at, uint16_t(8));
	uint32_t marks = 0;
	for (uint32_t segment = 0; segment < segments; ++segment) {
		uint32_t data;
		std::memcpy(&data, clip.data() + header_size + headers + segment * segment_row + data_at, sizeof(data));
		for (uint32_t n = 0; n < formats; ++n) {
			uint8_t& bits = clip[header_size + data + n];
			if (bits == whole_mark) { bits = whole_mark_8; ++marks; }
		}
	}
	if (marks == 0) { std::fprintf(stderr, "%s has no whole floats\n", name); std::exit(1); }
	seal(clip);
	put(name, { clip.data(), uint32_t(clip.size()) }, {});
}

// ACL 2.0 numbers the bits of a float otherwise: one stands for 3 bits, 17 for 19, and 18 for a whole float.
void as_version_7(const char* name, const compressed_tracks& tracks) {
	std::vector<uint8_t> clip(reinterpret_cast<const uint8_t*>(&tracks), reinterpret_cast<const uint8_t*>(&tracks) + tracks.get_size());
	uint32_t rates;
	std::memcpy(&rates, clip.data() + header_size + word, sizeof(rates));
	set(clip, version_at, uint16_t(7));
	for (uint32_t n = 0; n < tracks.get_num_tracks(); ++n) {
		uint8_t& rate = clip[header_size + rates + n];
		if (rate != 0 && rate != whole_rate && (rate < 3 || rate > 19)) { std::fprintf(stderr, "ACL 2.0 has no %u bits\n", rate); std::exit(1); }
		rate = rate == 0 ? 0 : rate == whole_rate ? 18 : uint8_t(rate - 2);
	}
	seal(clip);
	put(name, {}, { clip.data(), uint32_t(clip.size()) });
}

// Nothing public writes HoYoverse's layout of floats with a database, so this turns the usual one into it: segments of 16
// samples, of which the first and the last stay, and the rest go to the two tiers and the clip by turns.
void hoyoverse(const char* name, const compressed_tracks& tracks) {
	const uint8_t* source = reinterpret_cast<const uint8_t*>(&tracks) + header_size;
	uint32_t fields[5];
	std::memcpy(fields, source, sizeof(fields));
	const uint32_t count = tracks.get_num_tracks(), samples = tracks.get_num_samples_per_track(), pose_bits = fields[0];
	const uint8_t* rates = source + fields[1];
	const float* constants = reinterpret_cast<const float*>(source + fields[2]);
	const float* ranges = reinterpret_cast<const float*>(source + fields[3]);

	// Two bits a track, the first in the highest: 0 at rest, 1 constant, 2 moving.
	const uint32_t in_word = 16;
	std::vector<uint32_t> kinds((count + in_word - 1) / in_word);
	std::vector<uint8_t> formats;
	std::vector<float> kept_constants, kept_ranges;
	for (uint32_t n = 0; n < count; ++n) {
		uint32_t kind = 2;
		if (rates[n] == 0) {
			kind = *constants != 0.0F ? 1 : 0;
			if (kind == 1) kept_constants.push_back(*constants);
			++constants;
		} else {
			const bool whole = rates[n] == whole_rate;
			kept_ranges.push_back(whole ? 0.0F : ranges[0]);
			kept_ranges.push_back(whole ? 1.0F : ranges[1]);
			ranges += whole ? 0 : 2;
			formats.push_back(rates[n]);
		}
		kinds[n / in_word] |= kind << (2 * (in_word - 1 - n % in_word));
	}

	const uint32_t of_segment = 16, segments = (samples + of_segment - 1) / of_segment;
	// What a clip or a chunk says of a segment, and the table that a database makes of them when it is read.
	const uint32_t segment_row = 5 * word, table_header = 2 * word, table_row = 4 * word;
	// The seven fields that are set below.
	std::vector<uint8_t> clip(header_size + 7 * word);
	std::memcpy(clip.data(), &tracks, header_size);
	set(clip, version_at, uint16_t(compressed_tracks_version16::vHoYo));
	set(clip, flags_at, has_database);
	const auto here = [&clip]() { return uint32_t(clip.size() - header_size); };
	const auto field = [&clip](uint32_t n, uint32_t value) { set(clip, header_size + n * word, value); };
	field(0, uint32_t(formats.size()));
	field(1, segments);
	for (uint32_t n = 0; n < segments; ++n) append(clip, n * of_segment);
	append(clip, ~0U);
	field(2, here());
	const size_t headers = clip.size();
	clip.resize(clip.size() + segments * segment_row);
	field(3, here());
	for (uint32_t of_word : kinds) append(clip, of_word);
	field(4, here());
	append(clip, 0U);
	field(5, here());
	for (float value : kept_constants) append(clip, value);
	field(6, here());
	for (float value : kept_ranges) append(clip, value);

	// A chunk has three words, and then a row for each segment.
	const uint32_t chunk_header = 3 * word;
	std::vector<uint8_t> tiers[2];
	for (uint32_t tier = 0; tier < 2; ++tier) {
		append(tiers[tier], 0U);
		append(tiers[tier], 0U);
		append(tiers[tier], segments);
		tiers[tier].resize(chunk_header + segments * segment_row);
	}
	for (uint32_t segment = 0; segment < segments; ++segment) {
		const uint32_t first = segment * of_segment, last = std::min(first + of_segment, samples) - 1;
		// Those of the two tiers, and of the clip.
		uint32_t kept[3] = {};
		bit_writer stream[3];
		for (uint32_t n = first; n <= last; ++n) {
			const uint32_t to = n == first || n == last ? 2 : n % 3;
			kept[to] |= 0x80000000U >> (n - first);
			stream[to].copy(source + fields[4], size_t(n) * pose_bits, pose_bits);
		}
		align(clip, word);
		const uint32_t header[] = { pose_bits, 0, 0, here(), kept[2] };
		std::memcpy(clip.data() + headers + segment * segment_row, header, segment_row);
		clip.insert(clip.end(), formats.begin(), formats.end());
		align(clip, word);
		clip.insert(clip.end(), stream[2].bytes.begin(), stream[2].bytes.end());
		for (uint32_t tier = 0; tier < 2; ++tier) {
			align(tiers[tier], word);
			const uint32_t row[] = { 0, kept[tier], uint32_t(tiers[tier].size()), 0, table_header + segment * table_row };
			std::memcpy(tiers[tier].data() + chunk_header + segment * segment_row, row, segment_row);
			tiers[tier].insert(tiers[tier].end(), stream[tier].bytes.begin(), stream[tier].bytes.end());
		}
	}
	clip.resize(clip.size() + past_the_end);
	seal(clip);
	uint32_t hash;
	std::memcpy(&hash, clip.data() + hash_at, sizeof(hash));

	std::vector<uint8_t> bulk;
	for (std::vector<uint8_t>& tier : tiers) {
		tier.resize(tier.size() + past_the_end);
		align(tier, word);
		set(tier, word, uint32_t(tier.size()));
		for (uint32_t segment = 0; segment < segments; ++segment) set(tier, chunk_header + segment * segment_row, hash);
		bulk.insert(bulk.end(), tier.begin(), tier.end());
	}
	std::vector<uint8_t> database(sealed);
	const uint32_t medium = uint32_t(tiers[0].size()), low = uint32_t(tiers[1].size());
	append(database, database_tag);
	append(database, uint32_t(compressed_tracks_version16::vHoYo));
	// A chunk for each tier, the most bytes of one, a clip, its segments, and where the list of clips is: after the header
	// and a row of two words for each chunk. The samples are not in the database.
	const uint32_t most = 1024 * 1024, header_end = 64 - sealed, clips_at = header_end + 2 * 2 * word;
	const uint32_t header[] = { 1, 1, most, 1, segments, clips_at, medium, low, ~0U, ~0U };
	for (uint32_t value : header) append(database, value);
	append(database, hash32(tiers[0].data(), medium));
	append(database, hash32(tiers[1].data(), low));
	const uint32_t rows[] = { medium, 0, low, 0, hash, 0 };
	for (uint32_t value : rows) append(database, value);
	database.resize(database.size() + past_the_end);
	seal(database);
	const auto whole = [](const std::vector<uint8_t>& bytes) { return part{ bytes.data(), uint32_t(bytes.size()) }; };
	put(name, {}, whole(clip), whole(database), whole(bulk));
}

template<class track_type, class desc_type, class value_fn>
compressed_tracks* floats(const char* name, uint32_t samples, value_fn value) {
	const uint32_t count = 11;
	track_array tracks(heap, count);
	for (uint32_t n = 0; n < count; ++n) {
		desc_type desc;
		desc.output_index = n;
		desc.precision = n == 5 ? 0.0F : 0.001F;
		track_type track = track_type::make_reserve(desc, heap, samples, 60.0F);
		for (uint32_t sample = 0; sample < samples; ++sample) {
			const float t = float(sample) * 0.11F + float(n);
			const float a = n == 0 ? 0.0F : n == 1 ? 7.25F : n == 5 ? std::sin(t) * 1.0e7F : std::sin(t) * float(n);
			track[sample] = value(a, a * 0.5F + 1.0F, -a, n == 1 ? 2.0F : std::cos(t));
		}
		tracks[n] = std::move(track);
	}
	output_stats stats;
	compressed_tracks* result = nullptr;
	check(compress_track_list(heap, tracks, compression_settings(), result, stats));
	put(name, {}, of(result));
	return result;
}
}

int main(int count, char** args) {
	if (count != 2) { std::fprintf(stderr, "usage: make <pack>\n"); return 1; }
	qvvf_transform_error_metric metric;
	compression_settings packed = get_default_compression_settings();
	packed.error_metric = &metric;
	packed.optimize_loops = false;
	packed.keyframe_stripping.strip_trivial = false;

	put("one segment", of(compress(bones(9, 12, false), packed)), {});
	put("several segments", of(compress(bones(21, 97, false), packed)), {});
	put("scaled", of(compress(bones(35, 70, true), packed)), {});
	put("one sample", of(compress(bones(5, 1, true), packed)), {});
	put("two samples", of(compress(bones(5, 2, true), packed)), {});
	const compressed_tracks* exact = compress(bones(13, 40, true, false, false, true), packed);
	put("whole floats among packed", of(exact), {});
	as_version_8("whole floats among packed, marked by 32", *exact);
	put("standing", of(compress(standing(), packed)), {});

	compression_settings loops = packed;
	loops.optimize_loops = true;
	put("wraps", of(compress(bones(6, 45, true, true), loops)), {});

	loops.keyframe_stripping.proportion = 0.5F;
	put("wraps, samples left out", of(compress(bones(6, 45, true, true), loops)), {});

	additive_qvvf_transform_error_metric<additive_clip_format8::additive1> added_metric;
	compression_settings added = packed;
	added.error_metric = &added_metric;
	{
		output_stats stats;
		compressed_tracks* result = nullptr;
		check(compress_track_list(heap, bones(9, 40, false, false, true), added, bones(9, 40, false), additive_clip_format8::additive1, result, stats));
		put("added to another", of(result), {});
	}

	compression_settings whole = packed;
	whole.rotation_format = rotation_format8::quatf_full;
	whole.translation_format = whole.scale_format = vector_format8::vector3f_full;
	put("whole floats", of(compress(bones(6, 20, true), whole)), {});
	whole.rotation_format = rotation_format8::quatf_drop_w_full;
	put("whole floats without w", of(compress(bones(11, 40, true), whole)), {});
	whole.translation_format = vector_format8::vector3f_variable;
	put("some packed, some whole", of(compress(bones(11, 40, true), whole)), {});

	compression_settings stripped = packed;
	stripped.keyframe_stripping.proportion = 0.4F;
	put("samples left out", of(compress(bones(9, 80, true), stripped)), {});

	compression_settings split = packed;
	split.enable_database_support = true;
	const compressed_tracks* sources[] = { compress(bones(9, 80, true), split), compress(bones(13, 50, false), split) };
	compression_database_settings tiers;
	compressed_tracks* halves[2] = {};
	compressed_database* one_tier = nullptr;
	check(build_database(heap, tiers, sources, 2, halves, one_tier));
	put("split, one tier", of(halves[0]), {}, { one_tier, one_tier->get_size() });
	tiers.medium_importance_tier_proportion = 0.3F;
	tiers.low_importance_tier_proportion = 0.3F;
	compressed_tracks* results[2] = {};
	compressed_database* database = nullptr;
	check(build_database(heap, tiers, sources, 2, results, database));
	put("split, one database", of(results[0]), {}, { database, database->get_size() });
	compressed_database* apart = nullptr;
	uint8_t* medium = nullptr;
	uint8_t* low = nullptr;
	check(split_database_bulk_data(heap, *database, apart, medium, low));
	std::vector<uint8_t> bulk(medium, medium + apart->get_bulk_data_size(quality_tier::medium_importance));
	bulk.resize((bulk.size() + 3) & ~size_t(3));
	bulk.insert(bulk.end(), low, low + apart->get_bulk_data_size(quality_tier::lowest_importance));
	put("split, samples apart", of(results[1]), {}, { apart, apart->get_size() }, { bulk.data(), uint32_t(bulk.size()) });

	const compressed_tracks* curves = floats<track_float1f, track_desc_scalarf>("one float", 40, [](float a, float, float, float) { return a; });
	hoyoverse("one float, split by HoYoverse", *curves);
	as_version_7("one float, by ACL 2.0", *curves);
	floats<track_float2f, track_desc_scalarf>("two floats", 9, [](float a, float b, float, float) { return rtm::float2f{ a, b }; });
	floats<track_float3f, track_desc_scalarf>("three floats", 40, [](float a, float b, float c, float) { return rtm::float3f{ a, b, c }; });
	floats<track_float4f, track_desc_scalarf>("four floats", 40, [](float a, float b, float c, float d) { return rtm::float4f{ a, b, c, d }; });
	floats<track_vector4f, track_desc_scalarf>("vectors", 12, [](float a, float b, float c, float d) { return rtm::vector_set(a, b, c, d); });

	std::FILE* file = std::fopen(args[1], "wb");
	if (file == nullptr) { std::fprintf(stderr, "%s cannot be written\n", args[1]); return 1; }
	std::fwrite(pack.data(), 1, pack.size(), file);
	std::fclose(file);
	std::printf("%u clips, %zu bytes\n", pack[4], pack.size());
	return 0;
}
