// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

// The original decoder over a file of clips. `dump` writes poses to compare with, and the other modes time it.
#define NOMINMAX
#include <windows.h>
#include <acl/core/ansi_allocator.h>
#include <acl/core/compressed_database.h>
#include <acl/core/compressed_tracks.h>
#include <acl/decompression/database/database.h>
#include <acl/decompression/database/null_database_streamer.h>
#include <acl/decompression/decompress.h>

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <string>
#include <vector>

using namespace acl;

namespace {
constexpr auto every_version = compressed_tracks_version16::any;

struct database_settings : default_database_settings {
	static constexpr compressed_tracks_version16 version_supported() { return every_version; }
};

struct transform_settings : default_transform_decompression_settings {
	using database_settings_type = database_settings;
	static constexpr compressed_tracks_version16 version_supported() { return every_version; }
#if defined(EVERY_FORMAT)
	// Left out otherwise, as the original is faster without them and no game measured has them.
	static constexpr bool is_rotation_format_supported(rotation_format8) { return true; }
	static constexpr bool is_translation_format_supported(vector_format8) { return true; }
	static constexpr bool is_scale_format_supported(vector_format8) { return true; }
#endif
};

struct float_settings : default_scalar_decompression_settings {
	static constexpr compressed_tracks_version16 version_supported() { return every_version; }
};

struct hoyo_settings : default_hoyo_scalar_decompression_settings {
	using database_settings_type = database_settings;
	static constexpr compressed_tracks_version16 version_supported() { return every_version; }
	static constexpr bool skip_initialize_safety_checks() { return true; }
};

// Ten floats a transform, and the floats of the other tracks in a row.
struct writer : track_writer {
	float* at;
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_rotation(uint32_t n, rtm::quatf_arg0 v) { rtm::quat_store(v, at + n * 10); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_translation(uint32_t n, rtm::vector4f_arg0 v) { rtm::vector_store3(v, at + n * 10 + 4); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_scale(uint32_t n, rtm::vector4f_arg0 v) { rtm::vector_store3(v, at + n * 10 + 7); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_float1(uint32_t n, rtm::scalarf_arg0 v) { rtm::scalar_store(v, at + n); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_float2(uint32_t n, rtm::vector4f_arg0 v) { rtm::vector_store2(v, at + n * 2); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_float3(uint32_t n, rtm::vector4f_arg0 v) { rtm::vector_store3(v, at + n * 3); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_float4(uint32_t n, rtm::vector4f_arg0 v) { rtm::vector_store(v, at + n * 4); }
	RTM_FORCE_INLINE void RTM_SIMD_CALL write_vector4(uint32_t n, rtm::vector4f_arg0 v) { rtm::vector_store(v, at + n * 4); }
};

// The parts are the transforms, the floats, the database and its samples.
struct clip {
	std::string name;
	const uint8_t* part[4];
	uint32_t size[4];
};

ansi_allocator heap;

[[noreturn]] void fail(const char* what) {
	std::fprintf(stderr, "%s\n", what);
	std::exit(1);
}

template<class context_type>
bool initialize(context_type& context, const compressed_tracks& tracks, const database_context<database_settings>& database) {
	return tracks.has_database() && database.is_initialized() ? context.initialize(tracks, database) : context.initialize(tracks);
}

struct player {
	const compressed_tracks* transforms = nullptr;
	const compressed_tracks* floats = nullptr;
	database_context<database_settings> database;
	std::unique_ptr<null_database_streamer> medium, lowest;
	decompression_context<transform_settings> transform_context;
	decompression_context<float_settings> float_context;
	decompression_context<hoyo_settings> hoyo_context;
	bool is_hoyo = false;

	~player() { database.reset(); }

	bool open(const clip& from) {
		error_result error;
		if (from.size[0] != 0 && (transforms = make_compressed_tracks(from.part[0], &error)) == nullptr) return false;
		if (from.size[1] != 0 && (floats = make_compressed_tracks(from.part[1], &error)) == nullptr) return false;
		if (from.size[2] != 0 && !open_database(from)) return false;
		if (transforms != nullptr && !initialize(transform_context, *transforms, database)) return false;
		if (floats == nullptr) return true;
		is_hoyo = floats->get_version() == compressed_tracks_version16::vHoYo;
		return is_hoyo ? initialize(hoyo_context, *floats, database) : float_context.initialize(*floats);
	}

	bool open_database(const clip& from) {
		error_result error;
		const compressed_database* tiers = make_compressed_database(from.part[2], &error);
		if (tiers == nullptr) return false;
		if (tiers->is_bulk_data_inline()) return database.initialize(heap, *tiers);
		const uint32_t medium_size = tiers->get_bulk_data_size(quality_tier::medium_importance);
		const uint32_t lowest_size = tiers->get_bulk_data_size(quality_tier::lowest_importance);
		const uint32_t lowest_at = align_to(medium_size, 4);
		if (lowest_at + lowest_size > from.size[3]) return false;
		static const uint8_t none[16] = {};
		const uint8_t* bulk = from.size[3] != 0 ? from.part[3] : none;
		medium = std::make_unique<null_database_streamer>(bulk, medium_size);
		lowest = std::make_unique<null_database_streamer>(bulk + lowest_at, lowest_size);
		if (!database.initialize(heap, *tiers, *medium, *lowest)) return false;
		if (medium_size != 0) database.stream_in(quality_tier::medium_importance);
		if (lowest_size != 0) database.stream_in(quality_tier::lowest_importance);
		return true;
	}

	const compressed_tracks& any() const { return transforms != nullptr ? *transforms : *floats; }
	uint32_t bones() const { return transforms != nullptr ? transforms->get_num_tracks() : 0; }
	uint32_t values() const { return floats != nullptr ? floats->get_num_tracks() * get_track_num_sample_elements(floats->get_track_type()) : 0; }

	template<class context_type>
	static void decode(context_type& context, float time, float* out) {
		writer to;
		to.at = out;
		context.seek(time, sample_rounding_policy::none);
		context.decompress_tracks(to);
	}

	void pose(float time, float* bones, float* values) {
		if (transforms != nullptr) decode(transform_context, time, bones);
		if (floats == nullptr) return;
		if (is_hoyo) decode(hoyo_context, time, values);
		else decode(float_context, time, values);
	}
};

// `tools/clips` says how the file is laid out. The original wants its buffers at multiples of 16.
// The original reads whole vectors, and so some bytes past the end of a buffer.
constexpr size_t past_the_end = 64;

std::vector<clip> read(const char* path) {
	std::FILE* file = std::fopen(path, "rb");
	if (file == nullptr) fail("the file of clips cannot be read");
	_fseeki64(file, 0, SEEK_END);
	const size_t size = size_t(_ftelli64(file));
	_fseeki64(file, 0, SEEK_SET);
	// It is kept until the program ends.
	uint8_t* bytes = static_cast<uint8_t*>(_aligned_malloc(size + past_the_end, 64));
	if (bytes == nullptr || std::fread(bytes, 1, size, file) != size) fail("the file of clips cannot be read");
	std::fclose(file);
	std::memset(bytes + size, 0, past_the_end);

	uint32_t count;
	std::memcpy(&count, bytes + 4, 4);
	size_t at = 8;
	std::vector<clip> clips(count);
	for (clip& one : clips) {
		uint32_t sizes[5];
		std::memcpy(sizes, bytes + at, sizeof(sizes));
		at += sizeof(sizes);
		one.name.assign(reinterpret_cast<const char*>(bytes) + at, sizes[4]);
		at += sizes[4];
		for (int part = 0; part < 4; ++part) {
			at = (at + 15) & ~size_t(15);
			one.part[part] = bytes + at;
			one.size[part] = sizes[part];
			at += sizes[part];
		}
	}
	return clips;
}

// Room for the largest pose.
std::vector<float> bones(1 << 20), values(1 << 20);

void dump(const std::vector<clip>& clips, const char* path) {
	std::FILE* to = std::fopen(path, "wb");
	if (to == nullptr) fail("the poses cannot be written");
	const auto write = [to](const void* data, size_t words) { std::fwrite(data, 4, words, to); };
	const float parts[] = { 0.0F, 0.13F, 0.29F, 0.5F, 0.61F, 0.77F, 0.93F, 1.0F };
	int refused = 0;
	for (const clip& one : clips) {
		player player;
		if (!player.open(one)) {
			const uint32_t none[3] = {};
			write(none, 3);
			++refused;
			continue;
		}
		// Ten floats a bone: its rotation, its translation and its scale.
		const uint32_t sizes[] = { player.bones() * 10, player.values(), uint32_t(std::size(parts)) };
		write(sizes, 3);
		for (float part : parts) {
			const float time = player.any().get_finite_duration(sample_looping_policy::clamp) * part;
			std::fill_n(bones.data(), sizes[0], 0.0F);
			std::fill_n(values.data(), sizes[1], 0.0F);
			player.pose(time, bones.data(), values.data());
			write(&time, 1);
			write(bones.data(), sizes[0]);
			write(values.data(), sizes[1]);
		}
	}
	std::fclose(to);
	std::printf("%zu clips, %d not opened\n", clips.size(), refused);
}

// These and the numbers of `seek` are as in `tools/bench`.
constexpr float poses_a_second = 60.0F;
constexpr float first_time = 0.1F;

uint64_t play(player& player, const std::string& mode) {
	const uint32_t samples = player.any().get_num_samples_per_track();
	const float rate = player.any().get_sample_rate(), duration = player.any().get_finite_duration(sample_looping_policy::clamp);
	const uint32_t poses = mode == "every" ? samples : std::max(1U, uint32_t(duration * poses_a_second));
	uint32_t seed = 1;
	for (uint32_t n = 0; n < poses; ++n) {
		float time = float(n) / (mode == "every" ? rate : poses_a_second);
		if (mode == "seek") {
			seed = seed * 1664525 + 1013904223;
			time = duration * float(seed >> 8) / float(1 << 24);
		}
		player.pose(time, bones.data(), values.data());
	}
	return uint64_t(poses) * player.bones();
}

void time(const std::vector<clip>& clips, const std::string& mode, int passes) {
	std::vector<std::unique_ptr<player>> players;
	for (const clip& one : clips) {
		auto opened = std::make_unique<player>();
		if (opened->open(one)) players.push_back(std::move(opened));
	}
	std::vector<double> times;
	uint64_t done = 0;
	for (int pass = 0; pass < passes; ++pass) {
		done = 0;
		const auto from = std::chrono::steady_clock::now();
		if (mode == "open") {
			for (const clip& one : clips) {
				player player;
				if (!player.open(one)) continue;
				player.pose(first_time, bones.data(), values.data());
				done += player.bones();
			}
		} else {
			for (auto& player : players) done += play(*player, mode);
		}
		times.push_back(std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - from).count());
	}
	std::sort(times.begin(), times.end());
	const double median = times[times.size() / 2];
	std::printf("%s: median %.3f ms, least %.3f, most %.3f; %llu bones, %.2f ns a bone\n", mode.c_str(), median, times.front(), times.back(),
		static_cast<unsigned long long>(done), median * 1e6 / double(done));
}
}

int main(int count, char** args) {
	const std::string mode = count > 1 ? args[1] : "";
	if (mode == "dump" && count == 4) {
		dump(read(args[2]), args[3]);
		return 0;
	}
	const int passes = count > 3 ? std::atoi(args[3]) : 5;
	const bool timed = mode == "open" || mode == "every" || mode == "play" || mode == "seek";
	if (!timed || count < 3 || count > 4 || passes < 1) fail("usage: original dump <pack> <poses>\n       original open|every|play|seek <pack> [passes]");
	time(read(args[2]), mode, passes);
	return 0;
}
